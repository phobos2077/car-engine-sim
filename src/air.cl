// Air as particles that hop between cells (lattice Boltzmann, 19 directions): flow and sound in one calculation, at the true ratio
// of flow speed to sound speed. Eddies smaller than a cell act as extra viscosity (Smagorinsky). Collision: BGK, recursively regularized to third order
// (Malaspinas 2015, Coreixas 2017), which swallows ripples of the grid but not the eddies.
// One copy of the state, streamed in place in two kinds of steps (AA pattern).
// Set in front of this: NX NY NZ N, TAU, CS2 (Smagorinsky constant squared), SPONGE (cells).
#define Q 19
constant int CX[Q] = {0, 1,-1, 0, 0, 0, 0, 1,-1, 1,-1, 1,-1, 1,-1, 0, 0, 0, 0};
constant int CY[Q] = {0, 0, 0, 1,-1, 0, 0, 1,-1,-1, 1, 0, 0, 0, 0, 1,-1, 1,-1};
constant int CZ[Q] = {0, 0, 0, 0, 0, 1,-1, 0, 0, 0, 0, 1,-1,-1, 1, 1,-1,-1, 1};
#define W(i) ((i) == 0 ? 1.0f / 3.0f : (i) < 7 ? 1.0f / 18.0f : 1.0f / 36.0f)
#define OPP(i) ((i) == 0 ? 0 : (((i) - 1) ^ 1) + 1)
#define AT(x, i) ((uint)(i) * (uint)N + (x))
// kinds of cells
#define FLUID 0
#define NEAR 1      // fluid with a wall beside it
#define SOLID 2
#define ROAD 3      // solid that moves with the wind: the car stands still here
#define FAR 4       // undisturbed air

// Third-order part: `a` holds xxy, yzz, xzz, xyy, xxz, yyz.
inline float third(int i, const float *a) {
	float x = CX[i], y = CY[i], z = CZ[i], c = 1.0f / 3.0f;
	float xxy = (x * x - c) * y, yzz = (z * z - c) * y, xzz = (z * z - c) * x, xyy = (y * y - c) * x, xxz = (x * x - c) * z, yyz = (y * y - c) * z;
	return W(i) * 4.5f * (3.0f * ((xxy + yzz) * (a[0] + a[1]) + (xzz + xyy) * (a[2] + a[3]) + (xxz + yyz) * (a[4] + a[5]))
			+ (xxy - yzz) * (a[0] - a[1]) + (xzz - xyy) * (a[2] - a[3]) + (xxz - yyz) * (a[4] - a[5]));
}
inline float eq(int i, float r, float ux, float uy, float uz) {     // without the resting share W
	float cu = 3.0f * (CX[i] * ux + CY[i] * uy + CZ[i] * uz);
	return W(i) * (r + (1.0f + r) * (cu + 0.5f * cu * cu - 1.5f * (ux * ux + uy * uy + uz * uz)));
}

inline void collide(float *f, uchar kind, int x, int y, int z, float ux0, float uz0) {
	if (kind == FAR) {
		for (int i = 0; i < Q; i++) f[i] = eq(i, 0.0f, ux0, 0.0f, uz0);
		return;
	}
	float r = 0.0f, ux = 0.0f, uy = 0.0f, uz = 0.0f;
	for (int i = 0; i < Q; i++) { r += f[i]; ux += CX[i] * f[i]; uy += CY[i] * f[i]; uz += CZ[i] * f[i]; }
	float k = 1.0f / (1.0f + r);
	ux *= k; uy *= k; uz *= k;
	float m = 1.0f + r;
	float e3[6] = {m * ux * ux * uy, m * uy * uz * uz, m * ux * uz * uz, m * ux * uy * uy, m * ux * ux * uz, m * uy * uy * uz};
	float e[Q], xx = 0.0f, yy = 0.0f, zz = 0.0f, xy = 0.0f, xz = 0.0f, yz = 0.0f;
	for (int i = 0; i < Q; i++) {
		e[i] = eq(i, r, ux, uy, uz) + third(i, e3);
		float d = f[i] - e[i];
		xx += CX[i] * CX[i] * d; yy += CY[i] * CY[i] * d; zz += CZ[i] * CZ[i] * d;
		xy += CX[i] * CY[i] * d; xz += CX[i] * CZ[i] * d; yz += CY[i] * CZ[i] * d;
	}
	float strain = sqrt(xx * xx + yy * yy + zz * zz + 2.0f * (xy * xy + xz * xz + yz * yz));
	float tau = 0.5f * (TAU + sqrt(TAU * TAU + 25.4558f * CS2 * strain * k));
	if (y < 4) tau += 0.05f;      // calm over the road, or its cells ring against each other
	float keep = 1.0f - 1.0f / tau, tr = (xx + yy + zz) / 3.0f;
	// towards the edges everything fades into undisturbed air, or sound would come back from there
	int far_ = min(min(min(x, NX - 1 - x), NY - 1 - y), min(z, NZ - 1 - z));
	float s = far_ < SPONGE ? (float)(SPONGE - far_) / SPONGE : 0.0f;
	s = 0.02f * s * s;
	float n3[6] = {2.0f * ux * xy + uy * xx, 2.0f * uz * yz + uy * zz, 2.0f * uz * xz + ux * zz, 2.0f * uy * xy + ux * yy, 2.0f * ux * xz + uz * xx, 2.0f * uy * yz + uz * yy};
	for (int i = 0; i < Q; i++) {
		float h = CX[i] * CX[i] * xx + CY[i] * CY[i] * yy + CZ[i] * CZ[i] * zz
				+ 2.0f * (CX[i] * CY[i] * xy + CX[i] * CZ[i] * xz + CY[i] * CZ[i] * yz) - tr;
		f[i] = e[i] + keep * (4.5f * W(i) * h + third(i, n3));
		if (s > 0.0f) f[i] += s * (eq(i, 0.0f, ux0, 0.0f, uz0) - f[i]);
	}
}

inline uint next(int x, int y, int z, int i, int sign) {
	int a = x + sign * CX[i], b = y + sign * CY[i], c = z + sign * CZ[i];
	a = a < 0 ? NX - 1 : a >= NX ? 0 : a;
	b = b < 0 ? NY - 1 : b >= NY ? 0 : b;
	c = c < 0 ? NZ - 1 : c >= NZ ? 0 : c;
	return (uint)a + (uint)NX * ((uint)b + (uint)NY * (uint)c);
}

kernel void start(global float *a, global const uchar *kind, float ux, float uz) {
	uint n = get_global_id(0);
	bool still = kind[n] >= 8;                // air that starts at rest: the cabin
	for (int i = 0; i < Q; i++) a[AT(n, i)] = still ? 0.0f : eq(i, 0.0f, ux, 0.0f, uz);
}

// Everything has arrived in its own cell; what leaves is put into the opposite places.
kernel void even(global float *a, global const uchar *kind, float ux, float uz) {
	uint n = get_global_id(0);
	uchar k = kind[n] & 7;
	if (k == SOLID || k == ROAD) return;
	int x = n % NX, y = (n / NX) % NY, z = n / (NX * NY);
	float f[Q];
	for (int i = 0; i < Q; i++) f[i] = a[AT(n, i)];
	collide(f, k, x, y, z, ux, uz);
	for (int i = 0; i < Q; i++) a[AT(n, OPP(i))] = f[i];
}

// Fetches from the neighbours what they left for this cell, and puts what leaves straight into their places.
kernel void odd(global float *a, global const uchar *kind, float ux, float uz) {
	uint n = get_global_id(0);
	uchar k = kind[n] & 7;
	if (k == SOLID || k == ROAD) return;
	int x = n % NX, y = (n / NX) % NY, z = n / (NX * NY);
	float f[Q];
	uint at[Q];
	uchar wall[Q];
	for (int i = 0; i < Q; i++) { at[i] = next(x, y, z, i, 1); wall[i] = 0; }
	if (k == NEAR) for (int i = 1; i < Q; i++) { uchar w = kind[at[i]] & 7; wall[i] = w == SOLID || w == ROAD ? w : 0; }
	for (int i = 0; i < Q; i++) {
		int o = OPP(i);
		// off a wall comes what went towards it, off the road with a push
		if (wall[o]) f[i] = a[AT(n, i)] + (wall[o] == ROAD ? 6.0f * W(i) * (CX[i] * ux + CZ[i] * uz) : 0.0f);
		else f[i] = a[AT(at[o], o)];
	}
	collide(f, k, x, y, z, ux, uz);
	for (int i = 0; i < Q; i++) {
		int o = OPP(i);
		if (wall[i]) a[AT(n, o)] = f[i] + (wall[i] == ROAD ? 6.0f * W(i) * (CX[o] * ux + CZ[o] * uz) : 0.0f);
		else a[AT(at[i], i)] = f[i];
	}
}

// Before an even step: density and velocity of chosen cells.
kernel void listen(global const float *a, global const uint *cells, global float *out, uint from) {
	uint p = get_global_id(0), n = cells[p];
	float r = 0.0f, ux = 0.0f, uy = 0.0f, uz = 0.0f;
	for (int i = 0; i < Q; i++) { float f = a[AT(n, i)]; r += f; ux += CX[i] * f; uy += CY[i] * f; uz += CZ[i] * f; }
	vstore4((float4)(r, ux / (1.0f + r), uy / (1.0f + r), uz / (1.0f + r)), from + p, out);
}
