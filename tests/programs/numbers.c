#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

struct mixed { char c; double d; short s; };

long factorial(int n) { return n <= 1 ? 1 : n * factorial(n - 1); }

int main(void) {
  short s = 32767;
  unsigned char uc = 255;
  unsigned int u = 0;
  long l = 1L << 40;
  long long ll = 9000000000LL;
  unsigned long int ul = 18446744073709551615UL;
  float f = 1.1f;
  double d = 7 / 2 + 7 / 2.0;
  bool b = 42;
  size_t n = sizeof(struct mixed);

  s++;
  uc += 2;
  u--;
  printf("%d %d %u %ld %lld %lu\n", s, uc, u, l, ll, ul);
  printf("%f %.2f %d %zu\n", f, d, b, n);
  printf("%zu %zu %zu %zu\n", sizeof(short), sizeof(long), sizeof(float),
         sizeof(double));
  printf("%zu %zu %zu\n", sizeof 'a', sizeof(1.0), sizeof(1 + 1L));
  printf("%d %d\n", -1 < 1u, -1 < 1L);
  printf("%d %d %d\n", (int)3.99, (int)-3.99, (char)300);
  printf("%.3f %d\n", (double)1 / 3, 1 / 3);
  printf("%d %d\n", INT_MAX, INT_MIN);
  printf("%ld %u\n", LONG_MAX, UINT_MAX);
  printf("%ld\n", factorial(20));
  printf("%d\n", 0.1 + 0.2 == 0.3);
  printf("%d\n", 0.1f == 0.1);
  printf("%x %o %#x %X\n", 255, 8, 255, 0xBEEFu);
  printf("%lx %ld\n", 0xFFFFFFFFFFL, 5000000000 % 7);
  int64_t big = INT64_MAX;
  uint8_t byte = 200;
  byte += 100;
  printf("%ld %d\n", big, byte);
  int i = 5;
  i *= 1.5;
  printf("%d %.1f\n", i, i ? 1 : 2.5);
  printf("%d %d\n", true + true, !b);
  printf("%.0f %.0f %.0f\n", 0.5, 1.5, 2.5);
  for (double x = 0; x < 1; x += 0.25) printf("%g ", x);
  printf("\n%d\n", (unsigned char)~0);
  printf("%d %u\n", -7 / 2, -7 % 3 + 10u);
  return 0;
}
