// Recorrido selectivo de Mamba: cada hilo lleva un canal de una secuencia. Direction = -1 la recorre al revés.
// De reuse-win-cli, (c) 2026 manju summoner, licencia MIT (ver licencias.txt).

cbuffer Constants : register(b0)
{
    uint Sequences;
    uint Length;
    uint SeqStride;
    uint PosStride;
    uint Channels;
    int Direction;
    uint DblStride;
    uint BOffset;
    uint COffset;
    uint ZStride;
    uint ZOffset;
    uint Pad0;
};

#define STATE 16
#define DT_RANK 4

StructuredBuffer<float> U : register(t0);
StructuredBuffer<float> Dbl : register(t1);
StructuredBuffer<float> Z : register(t2);
StructuredBuffer<float> A : register(t3);
StructuredBuffer<float> DSkip : register(t4);
StructuredBuffer<float> DtWeight : register(t5);
StructuredBuffer<float> DtBias : register(t6);
RWStructuredBuffer<float> Y : register(u0);

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint d = id.x;
    uint s = id.y;
    if (d >= Channels || s >= Sequences)
        return;

    float a[STATE];
    float h[STATE];
    [unroll] for (uint n = 0; n < STATE; n++)
    {
        a[n] = A[d * STATE + n];
        h[n] = 0;
    }
    float skip = DSkip[d];
    float dtWeight[DT_RANK];
    [unroll] for (uint r = 0; r < DT_RANK; r++)
        dtWeight[r] = DtWeight[d * DT_RANK + r];
    float dtBias = DtBias[d];

    for (uint i = 0; i < Length; i++)
    {
        uint pos = Direction > 0 ? i : Length - 1 - i;
        uint row = s * SeqStride + pos * PosStride;
        float u = U[row * Channels + d];
        uint dbl = row * DblStride;
        float dt = 0;
        [unroll] for (uint k = 0; k < DT_RANK; k++)
            dt = mad(Dbl[dbl + k], dtWeight[k], dt);
        dt += dtBias;

        dt = dt > 20 ? dt : log(1 + exp(dt));
        float du = dt * u;
        float y = 0;
        [unroll] for (uint n = 0; n < STATE; n++)
        {
            h[n] = mad(exp(dt * a[n]), h[n], du * Dbl[dbl + BOffset + n]);
            y = mad(h[n], Dbl[dbl + COffset + n], y);
        }
        y = mad(skip, u, y);
        float z = Z[row * ZStride + ZOffset + d];
        Y[row * Channels + d] = y * (z / (1 + exp(-z)));
    }
}
