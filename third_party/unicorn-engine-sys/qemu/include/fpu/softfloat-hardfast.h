#ifndef FPU_SOFTFLOAT_HARDFAST_H
#define FPU_SOFTFLOAT_HARDFAST_H

#if defined(_MSC_VER) && (defined(_M_X64) || defined(_M_IX86))
#include <xmmintrin.h>
#include <emmintrin.h>
#define HF_FAST_AVAILABLE 1
#define HF_INLINE static __forceinline
#define HF_OPAQUE(x) ((void)0)
#elif (defined(__GNUC__) || defined(__clang__)) && defined(__x86_64__) && defined(__SSE2__)
#include <xmmintrin.h>
#include <emmintrin.h>
#define HF_FAST_AVAILABLE 1
#define HF_INLINE static inline __attribute__((always_inline))
#define HF_OPAQUE(x) __asm__ __volatile__("" : "+x"(x))
#endif

#ifdef HF_FAST_AVAILABLE

typedef union {
    float32 s;
    float h;
} hf_union_float32;

typedef union {
    float64 s;
    double h;
} hf_union_float64;

HF_INLINE bool hf_f32_zon(float32 a)
{
    uint32_t e = (a >> 23) & 0xff;
    return (uint32_t)(e - 1) < 0xfe || (a & 0x7fffffff) == 0;
}

HF_INLINE bool hf_f64_zon(float64 a)
{
    uint64_t e = (a >> 52) & 0x7ff;
    return (uint64_t)(e - 1) < 0x7fe || (a & 0x7fffffffffffffffULL) == 0;
}

HF_INLINE bool hf_f32_zero(float32 r)
{
    return (r & 0x7fffffff) == 0;
}

HF_INLINE bool hf_f64_zero(float64 r)
{
    return (r & 0x7fffffffffffffffULL) == 0;
}

HF_INLINE bool hf_f32_plain(float32 r)
{
    uint32_t m = r & 0x7fffffff;
    return m > 0x00800000 && m < 0x7f800000;
}

HF_INLINE bool hf_f64_plain(float64 r)
{
    uint64_t m = r & 0x7fffffffffffffffULL;
    return m > 0x0010000000000000ULL && m < 0x7ff0000000000000ULL;
}

HF_INLINE int hf_f32_add_exact(float a, float b, float r)
{
    float bb = r - a;
    float err = (a - (r - bb)) + (b - bb);
    if (err == 0.0f) {
        return 1;
    }
    return err - err == 0.0f ? 0 : -1;
}

HF_INLINE int hf_f32_sub_exact(float a, float b, float r)
{
    return hf_f32_add_exact(a, -b, r);
}

HF_INLINE int hf_f32_mul_exact(float a, float b, float r)
{
    return (double)a * (double)b == (double)r;
}

HF_INLINE int hf_f32_div_exact(float a, float b, float r)
{
    return (double)r * (double)b == (double)a;
}

HF_INLINE int hf_f64_add_exact(double a, double b, double r)
{
    double bb = r - a;
    double err = (a - (r - bb)) + (b - bb);
    if (err == 0.0) {
        return 1;
    }
    return err - err == 0.0 ? 0 : -1;
}

HF_INLINE int hf_f64_sub_exact(double a, double b, double r)
{
    return hf_f64_add_exact(a, -b, r);
}

HF_INLINE int hf_unknown_exact(double a, double b, double r)
{
    return -1;
}

enum {
    HF_ADD,
    HF_SUB,
    HF_MUL,
    HF_DIV,
};

#define HF_MEDIUM(fbits, ctype, sign_bit, abs_mask, inf_bits, min_bits)                 \
static ctype hf_##fbits##_medium(ctype a, ctype b, float_status *s, int opid,          \
                                 ctype (*slow)(ctype, ctype, float_status *))          \
{                                                                                    \
    hf_union_##ctype ua, ub, ur;                                                     \
    int flags = 0;                                                                   \
    int ex;                                                                          \
    ctype m;                                                                         \
    if (s->float_rounding_mode != float_round_nearest_even ||                        \
        (_mm_getcsr() & 0x8040u) != 0) {                                             \
        return slow(a, b, s);                                                        \
    }                                                                                \
    ua.s = a;                                                                        \
    ub.s = b;                                                                        \
    if (s->flush_inputs_to_zero) {                                                   \
        if ((ua.s & abs_mask) != 0 && (ua.s & (inf_bits)) == 0) {                    \
            ua.s &= sign_bit;                                                        \
            flags |= float_flag_input_denormal;                                      \
        }                                                                            \
        if ((ub.s & abs_mask) != 0 && (ub.s & (inf_bits)) == 0) {                    \
            ub.s &= sign_bit;                                                        \
            flags |= float_flag_input_denormal;                                      \
        }                                                                            \
    }                                                                                \
    if ((ua.s & (inf_bits)) == (inf_bits) || (ub.s & (inf_bits)) == (inf_bits)) {    \
        return slow(a, b, s);                                                        \
    }                                                                                \
    switch (opid) {                                                                  \
    case HF_ADD:                                                                     \
        ur.h = ua.h + ub.h;                                                          \
        ex = hf_##fbits##_add_exact(ua.h, ub.h, ur.h);                               \
        break;                                                                       \
    case HF_SUB:                                                                     \
        ur.h = ua.h - ub.h;                                                          \
        ex = hf_##fbits##_sub_exact(ua.h, ub.h, ur.h);                               \
        break;                                                                       \
    case HF_MUL:                                                                     \
        ur.h = ua.h * ub.h;                                                          \
        ex = hf_##fbits##_mul_exact(ua.h, ub.h, ur.h);                               \
        break;                                                                       \
    default:                                                                         \
        ur.h = ua.h / ub.h;                                                          \
        ex = hf_##fbits##_div_exact(ua.h, ub.h, ur.h);                               \
        break;                                                                       \
    }                                                                                \
    m = ur.s & abs_mask;                                                             \
    if (ex < 0 || m >= (inf_bits) || m == (min_bits)) {                              \
        return slow(a, b, s);                                                        \
    }                                                                                \
    if (m > (min_bits)) {                                                            \
        if (!ex) {                                                                   \
            flags |= float_flag_inexact;                                             \
        }                                                                            \
    } else if (m == 0 && ex) {                                                       \
    } else if (s->flush_to_zero) {                                                   \
        ur.s &= sign_bit;                                                            \
        flags |= float_flag_output_denormal;                                         \
    } else if (!ex) {                                                                \
        flags |= float_flag_inexact | float_flag_underflow;                          \
    }                                                                                \
    s->float_exception_flags |= flags;                                               \
    return ur.s;                                                                     \
}

HF_INLINE int hf_f64_mul_exact(double a, double b, double r)
{
    return -1;
}

HF_INLINE int hf_f64_div_exact(double a, double b, double r)
{
    return -1;
}

HF_MEDIUM(f32, float32, 0x80000000u, 0x7fffffffu, 0x7f800000u, 0x00800000u)
HF_MEDIUM(f64, float64, 0x8000000000000000ULL, 0x7fffffffffffffffULL,
          0x7ff0000000000000ULL, 0x0010000000000000ULL)

#undef HF_MEDIUM

#define HF_FAST2(fbits, ctype, a, b, s, op, opid, zero_ok, exact, slow)     \
    do {                                                                    \
        if (likely((s)->float_rounding_mode == float_round_nearest_even &&   \
                   hf_##fbits##_zon(a) && hf_##fbits##_zon(b))) {            \
            hf_union_##ctype ua_, ub_, ur_;                                    \
            ua_.s = (a);                                                    \
            ub_.s = (b);                                                    \
            ur_.h = ua_.h op ub_.h;                                         \
            if (likely(hf_##fbits##_plain(ur_.s) ||                         \
                       (hf_##fbits##_zero(ur_.s) && (zero_ok)))) {          \
                if (likely((s)->float_exception_flags & float_flag_inexact)) { \
                    return ur_.s;                                           \
                }                                                           \
                switch (exact(ua_.h, ub_.h, ur_.h)) {                       \
                case 1:                                                     \
                    return ur_.s;                                           \
                case 0:                                                     \
                    (s)->float_exception_flags |= float_flag_inexact;       \
                    return ur_.s;                                           \
                default:                                                    \
                    _mm_setcsr(_mm_getcsr() & ~0x20u);                      \
                    HF_OPAQUE(ua_.h);                                       \
                    HF_OPAQUE(ub_.h);                                       \
                    ur_.h = ua_.h op ub_.h;                                 \
                    HF_OPAQUE(ur_.h);                                       \
                    if (_mm_getcsr() & 0x20u) {                             \
                        (s)->float_exception_flags |= float_flag_inexact;   \
                    }                                                       \
                    return ur_.s;                                           \
                }                                                           \
            }                                                               \
        }                                                                   \
        return hf_##fbits##_medium((a), (b), (s), (opid), slow);            \
    } while (0)

#endif

#endif
