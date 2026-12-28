"""Vibration modes of objects from their shape, wall and material; writes them for the contact program."""
import numpy as np, scipy.linalg as la, os
RHO,C=1.2,343.0
DATA="data"   # set by build_things.py
def revolve(P,t,E,nu,rho,fmax,nmax,extra=0.):
    """Thin shell of revolution, meridian P (r,z), thickness t (per element or one value). Harmonic n -> list of (w, n, U[node,(ur,uz,v,rot)])."""
    N=len(P); t=np.broadcast_to(t,N-1).astype(float); out=[]
    gp,gw=np.polynomial.legendre.leggauss(3)
    for n in range(nmax+1):
        K=np.zeros((4*N,4*N)); M=np.zeros_like(K)
        for e in range(N-1):
            d=P[e+1]-P[e]; L=np.hypot(*d); sa,ca=d/L
            T=np.zeros((8,8))
            for a in (0,4):
                T[a+0,a+0]=sa;T[a+0,a+1]=ca   # u along the meridian
                T[a+1,a+2]=1                  # v around
                T[a+2,a+0]=ca;T[a+2,a+1]=-sa  # w outward
                T[a+3,a+3]=1                  # w'
            h=t[e]; Cm=E*h/(1-nu**2); Cb=E*h**3/12/(1-nu**2)
            Dm=np.array([[1,nu,0],[nu,1,0],[0,0,(1-nu)/2]])
            k=np.zeros((8,8)); m=np.zeros((8,8))
            for x,w in zip(gp,gw):
                q=(x+1)/2; s=q*L; r=max(P[e,0]+s*sa,1e-4)
                N1,N2=1-q,q
                H=np.array([1-3*q*q+2*q**3,L*(q-2*q*q+q**3),3*q*q-2*q**3,L*(-q*q+q**3)])
                H1=np.array([-6*q+6*q*q,L*(1-4*q+3*q*q),6*q-6*q*q,L*(-2*q+3*q*q)])/L
                H2=np.array([-6+12*q,L*(-4+6*q),6-12*q,L*(-2+6*q)])/L**2
                u=np.zeros(8);v=np.zeros(8);W=np.zeros(8);W1=np.zeros(8);W2=np.zeros(8);u1=np.zeros(8);v1=np.zeros(8)
                u[0],u[4]=N1,N2; v[1],v[5]=N1,N2; u1[0],u1[4]=-1/L,1/L; v1[1],v1[5]=-1/L,1/L
                for A,hh in((W,H),(W1,H1),(W2,H2)): A[[2,3,6,7]]=hh
                Bm=np.array([u1,(n*v+u*sa+W*ca)/r,v1-v*sa/r-n*u/r])
                Bb=np.array([-W2,(n*n*W+n*v*ca)/r**2-sa*W1/r,2*(n*W1/r-n*sa*W/r**2+ca*v1/r-sa*ca*v/r**2)])
                f=w*L/2*r*np.pi*(2 if n==0 else 1)
                k+=f*(Cm*Bm.T@Dm@Bm+Cb*Bb.T@Dm@Bb)
                m+=f*(rho*h+extra)*(np.outer(u,u)+np.outer(v,v)+np.outer(W,W))
            k=T.T@k@T; m=T.T@m@T; i=slice(4*e,4*e+8); K[i,i]+=k; M[i,i]+=m
        M[np.arange(4*N),np.arange(4*N)]+=1e-9*M.diagonal().max()
        w2,V=la.eigh(K,M,subset_by_value=(-np.inf,(2*np.pi*fmax)**2),driver='gvx',check_finite=False)
        for j,x in enumerate(w2):
            f=np.sqrt(max(x,0))/2/np.pi
            if f>12: out.append((f,n,V[:,j].reshape(N,4)))
        if n>3 and len(w2)==0: break
    return out
def normals(P):
    d=np.gradient(P,axis=0); L=np.hypot(d[:,0],d[:,1]); return np.c_[d[:,1]/L,-d[:,0]/L],L
def directions():
    e=np.radians([18.,30.,12.]); a=np.radians([20.,75.,140.]); return np.c_[np.cos(e)*np.cos(a),np.sin(e),np.cos(e)*np.sin(a)]
def air(F,Q,wn,dS,V):
    """Air shut in: modes that change the volume work against it (stiffness gamma P / V)."""
    s=(wn*dS).sum(1); i=np.flatnonzero(abs(s)>1e-3*abs(s).max()); o=(2*np.pi*F[i])**2
    w,U=la.eigh(np.diag(o)+1.4*101325/V*np.outer(s[i],s[i])); F=F.copy();Q=Q.copy();wn=wn.copy()
    F[i]=np.sqrt(np.maximum(w,0))/2/np.pi; Q[i]=np.tensordot(U.T,Q[i],1); wn[i]=U.T@wn[i]; return F,Q,wn
def loss(F,G):
    """Damping by the sound that leaves."""
    return 2*np.pi*(abs(G[:,0])**2)*.5*2*np.pi*F/RHO/C
EAR=np.array([.85,1.15,.45])   # from the foot of the thing: a person right beside it
def radiate(f,wn,X,dS,closed,size,base=None):
    """Pressure at the ear per unit modal acceleration: every patch of the surface with its true distance, and its mirror image in the ground."""
    y0=X[:,1].min(); X=X-[0,y0,0]; G=np.zeros((len(f),3),complex)
    H=[(np.linalg.norm(X*[1,m,1]-EAR,axis=1)) for m in(1,-1)]
    for b in range(0,len(f),200):
        k=2*np.pi*f[b:b+200]/C
        G[b:b+200,0]=sum(((wn[b:b+200]*dS)/R*np.exp(-1j*k[:,None]*R[None])).sum(1) for R in H)*RHO/4/np.pi
    ka=2*np.pi*f/C*size
    if not closed: G*=(ka/np.sqrt(1+ka**2))[:,None]
    return G
def expand(modes,P,ids,nth,closed,size,rng,split=.004,V=0):
    """Axisymmetric modes to points (y up) at rings `ids`; both orientations of every mode, slightly detuned by dents."""
    nrm,dl=normals(P); th=np.arange(96)*2*np.pi/96; tc=np.arange(nth)*2*np.pi/nth
    X=np.concatenate([np.stack([P[:,0]*np.cos(a),P[:,1],P[:,0]*np.sin(a)],1) for a in th])
    dS=np.tile(dl*P[:,0]*2*np.pi/96,96)
    pts=np.concatenate([np.stack([P[ids,0]*np.cos(a),P[ids,1],P[ids,0]*np.sin(a)],1) for a in tc])
    F=[];W=[];Q=[]
    for f,n,U in modes:
        wn=U[:,0]*nrm[:,0]+U[:,1]*nrm[:,1]
        for o in range(1 if n==0 else 2):
            c=lambda a:np.cos(n*a-o*np.pi/2)
            s=lambda a:np.sin(n*a-o*np.pi/2)
            F.append(f*(1+split*rng.normal())); W.append((wn[None]*c(th)[:,None]).ravel())
            u=U[ids]; cc,ss=c(tc)[:,None],s(tc)[:,None]; ur=u[None,:,0]*cc; uz=u[None,:,1]*cc; v=u[None,:,2]*ss
            Q.append(np.stack([ur*np.cos(tc)[:,None]-v*np.sin(tc)[:,None],uz,ur*np.sin(tc)[:,None]+v*np.cos(tc)[:,None]],2).reshape(-1,3))
    F=np.array(F);W=np.array(W);Q=np.array(Q)
    if V: F,Q,W=air(F,Q,W,dS,V)
    return F,Q,pts,radiate(F,W,X,dS,closed,size)
def save(name,F,Z,Q,pts,G,mass,I,com,vol):
    """Q: mass-normalised displacement [mode,point,3]. com = centre of mass (y); I = (Ix,Iy,Iz)."""
    pts=pts-com; z=loss(F,G); Z=Z+z
    with open(os.path.join(DATA,name+".obj"),"wb") as h:
        np.array([len(F),len(pts)],np.int32).tofile(h)
        np.array([mass,*I,vol],np.float64).tofile(h)
        for a in(F,Z,pts,Q.transpose(1,2,0),G.real,-G.imag): np.ascontiguousarray(a).astype(np.float64).tofile(h)
    print(f"{name}: {len(F)} modes {F.min():.0f}-{F.max():.0f} Hz, lowest {np.sort(F)[:6].round(0)}, mass {mass:.2f} kg",flush=True)
def poly(pts,h):
    o=[np.array(pts[0],float)]
    for a,b in zip(pts,pts[1:]):
        a,b=np.array(a,float),np.array(b,float); k=max(1,int(np.ceil(np.hypot(*(b-a))/h))); o+= [a+(b-a)*i/k for i in range(1,k+1)]
    return np.array(o)
def solid(P,t,rho,extra=0):
    d=np.diff(P,axis=0); L=np.hypot(d[:,0],d[:,1]); m=(P[1:]+P[:-1])/2; dm=2*np.pi*m[:,0]*L*(rho*np.broadcast_to(t,len(L))+extra)
    M=dm.sum(); y=(dm*m[:,1]).sum()/M; Iy=(dm*m[:,0]**2).sum(); Ix=Iy/2+(dm*(m[:,1]-y)**2).sum()
    vol=abs(np.trapezoid(np.pi*P[:,0]**2,P[:,1])); return M,(Ix,Iy,Ix),np.array([0,y,0]),vol
rng=np.random.default_rng(4)
def check():
    # tube, n=2: ring formula with the plate modulus
    R,t,E,nu,rho=.1,.002,2e11,.3,7850; m=revolve(np.c_[np.full(41,R),np.linspace(0,.4,41)],t,E,nu,rho,3000,4)
    for n in(2,3):
        th=n*(n*n-1)/np.sqrt(n*n+1)*np.sqrt(E*t*t/12/rho)/R**2/2/np.pi
        print("open tube n",n,"model",round(min(f for f,k,_ in m if k==n),1),"ring theory",round(th,1))
    # free disc: f = lam2 t/(4 pi a2) sqrt(E/3 rho(1-nu2)); lam2 = 5.36 (n=2), 9.00 (n=0), 12.44 (n=3)
    a=.15; m=revolve(np.c_[np.linspace(1e-4,a,60),np.zeros(60)],t,E,nu,rho,4000,4)
    for n,l in((2,5.36),(0,9.0),(3,12.44)):
        print("free disc n",n,"model",round(min(f for f,k,_ in m if k==n),1),"theory",round(l*t/(4*np.pi*a*a)*np.sqrt(E/(3*rho*(1-nu**2))),1))
def barrel():
    R,H,t=.286,.88,.0011; E,nu,rho=2.05e11,.3,7850
    hoop=lambda z:[(R,z-.02),(R+.009,z-.007),(R+.009,z+.007),(R,z+.02)]
    P=poly([(1e-3,.012),(R-.012,.012),(R-.010,0),(R+.003,0),(R,.02)]+hoop(.30)+hoop(.58)+[(R,H-.02),(R+.003,H),(R-.010,H),(R-.012,H-.012),(1e-3,H-.012)],.0095)
    m=revolve(P,t,E,nu,rho,6500,70)
    M,I,c,V=solid(P,t,rho); ids=[int(np.argmin(abs(P[:,1]-z)-P[:,0]*.5)) for z in(0,.30,.58,H)]
    F,Q,pts,G=expand(m,P,ids,72,True,R,rng,V=V)
    Z=(.0003+.85/F)*(.6+.8*rng.random(len(F)))       # steel with rust, seams and paint; slow modes lose more at the seams
    save("barrel",F,Z,Q,pts,G,M,I,c,V)
def pot():
    P=poly([(.012,0),(.085,0),(.118,.17),(.132,.172),(.134,.222)],.006); t=np.where(P[1:,1]>.171,.013,.009)
    E,nu,rho=1.4e10,.2,1950; m=revolve(P,t,E,nu,rho,11000,30); M,I,c,V=solid(P,t,rho)
    ids=[int(np.argmin(np.hypot(P[:,0]-r,P[:,1]-z))) for r,z in((.085,0),(.134,.222),(.132,.172),(.1,.08))]
    F,Q,pts,G=expand(m,P,ids,48,False,.12,rng,.01); Z=.006+.005*rng.random(len(F)); save("pot",F,Z,Q,pts,G,M,I,c,M/rho)
def grenade():
    a=np.linspace(-np.pi/2+.05,np.pi/2-.35,46); P=np.c_[.0325*np.cos(a),.0385*np.sin(a)]
    m=revolve(P,.0032,2.05e11,.29,7850,19000,9,extra=6.)    # steel case, filling that goes along and damps
    M,I,c,V=solid(P,.0032,7850,6.); ids=[4,12,19,26,33,45]
    F,Q,pts,G=expand(m,P,ids,30,True,.034,rng,.01); Z=.010+.012*rng.random(len(F))
    save("grenade",F,Z,Q,pts,G,.40,[x*.40/M for x in I],c,V)
