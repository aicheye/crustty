#include <stdio.h>
#include <stdlib.h>
struct P {
  int x;
  int y;
};
struct R {
  struct P a;
  struct P b;
};
int main() {
  int a[4];
  for (int i = 0; i < 4; i++)
    a[i] = i * i;
  int *p = &a[2];
  printf("%d\n", *p);
  struct R r;
  r.a.x = 1;
  r.b.y = 9;
  int *q = &r.b.y;
  *q = 10;
  printf("%d\n", r.b.y);
  struct R *rp = &r;
  rp->a.x = 7;
  struct P *pp = &rp->a;
  pp->y = 8;
  printf("%d %d\n", r.a.x, r.a.y);
  int *e = a + 4;
  int s = 0;
  for (int *it = a; it < e; it++)
    s += *it;
  printf("%d %d\n", s, (int)(e - a));
  return 0;
}
