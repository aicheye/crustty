#include <stdio.h>
#include <stdlib.h>
struct P {
  int x;
  int y;
};
struct L {
  char name[8];
  int v[3];
  struct P p;
};
int main() {
  int a[] = {1, 2, 3};
  int b[5] = {1, 2};
  char s[] = "hey";
  char t[10] = "ab";
  struct P p = {3, 4};
  int m[2][2] = {{1, 2}, {3, 4}};
  struct L l = {"bob", {1, 2, 3}, {8, 9}};
  printf("%d %d %d\n", (int)sizeof(a), a[2], b[4]);
  printf("%s %d %s %d\n", s, (int)sizeof(s), t, t[5]);
  printf("%d %d %d\n", p.y, m[1][0], l.p.y);
  printf("%s %d\n", l.name, l.v[2]);
  return 0;
}
