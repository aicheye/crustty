#include <stdio.h>
#include <stdlib.h>
int g(int *p) {
  (*p)++;
  return 0;
}
int main() {
  int a[3];
  a[0] = 1;
  a[1] = 1;
  a[2] = 1;
  int i = 0;
  a[i++] += 5;
  printf("%d %d %d\n", i, a[0], a[1]);
  int c = 0;
  a[g(&c)]++;
  printf("%d\n", c);
  int *p = a;
  *p++ = 7;
  *p++ = 8;
  printf("%d %d %d\n", a[0], a[1], (int)(p - a));
  int x;
  int y;
  x = y = 4;
  printf("%d\n", x + y);
  return 0;
}
