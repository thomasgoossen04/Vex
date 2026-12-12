// sysrng.c names advapi32 with an MSVC `#pragma comment`, which other compilers ignore.
#pragma GCC diagnostic ignored "-Wunknown-pragmas"
#include "src/rand/sysrng.c"
#include "src/symcipher/chacha20_sse2.c"
