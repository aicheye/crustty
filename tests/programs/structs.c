#include <stdio.h>
#include <stdlib.h>
struct P {
  int x;
  int y;
};
struct N {
  struct P p;
  int arr[3];
};
struct P mk(int a) {
  struct P p;
  p.x = a;
  p.y = a * 2;
  return p;
}
void mod(struct P p) { p.x = 99; }
int main() {
  struct P a = mk(3);
  struct P b = a;
  b.x = 1;
  mod(a);
  printf("%d %d %d\n", a.x, b.x, mk(4).y);
  struct N ns[2];
  ns[1].p.y = 3;
  ns[1].arr[2] = 8;
  ns[0] = ns[1];
  ns[1].arr[2] = 0;
  printf("%d %d\n", ns[0].p.y, ns[0].arr[2]);
  struct P *pp = &a;
  (*pp).x = 5;
  pp->y += 2;
  pp->y++;
  printf("%d %d\n", a.x, a.y);
  struct N *np = ns;
  np++;
  np->arr[0] = 4;
  printf("%d\n", ns[1].arr[0]);
  return 0;
}
