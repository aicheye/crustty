#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main() {
  int x = 0x01020304;
  char *c = (char *)&x;
  printf("%d %d %d\n", c[0], c[1], c[3]);
  c[0] = 9;
  printf("%x\n", x);
  int *h = malloc(8);
  h[0] = 258;
  char *q = (char *)h;
  printf("%d\n", q[0] + q[1]);
  free(h);
  return 0;
}
