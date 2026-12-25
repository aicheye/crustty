#include <stdio.h>
#include <string.h>

struct padded { char a; int b; char c; };
struct nested { char x; struct padded p[2]; double d; };
struct small { short s; char c; };
struct flags { _Bool on; unsigned char level; long total; float ratio; };

int main(void) {
  printf("%zu %zu %zu %zu\n", sizeof(struct padded), sizeof(struct nested),
         sizeof(struct small), sizeof(struct flags));
  struct nested n = {'x', {{'a', 1, 'c'}, {'d', 2, 'f'}}, 2.5}, m;
  m = n;
  m.p[1].b = 7;
  printf("%c %d %d %.1f\n", m.p[1].a, m.p[1].b, n.p[1].b, m.d);
  printf("%ld %ld\n", (char *)&n.p[1].b - (char *)&n, (char *)&n.d - (char *)&n);
  struct nested copy;
  memcpy(&copy, &m, sizeof copy);
  printf("%c %d %.1f\n", copy.p[0].c, copy.p[1].b, copy.d);
  struct flags f = {5, 300, 1L << 33, 0.5f};
  printf("%d %d %ld %.2f\n", f.on, f.level, f.total, f.ratio);
  double d = 1.0;
  unsigned char *bytes = (unsigned char *)&d;
  for (int i = 0; i < 8; i++) printf("%02x", bytes[i]);
  printf("\n");
  int x = 0x01020304;
  short *half = (short *)&x;
  printf("%x %x\n", half[0], *(char *)&x);
  return 0;
}
