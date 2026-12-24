#include <stdio.h>
#include <stdlib.h>
#include <string.h>
struct S {
  int m[2][3];
  char *names[2];
  struct S *self;
};
int main() {
  struct S s;
  for (int i = 0; i < 2; i++) {
    for (int j = 0; j < 3; j++)
      s.m[i][j] = i + j;
    s.names[i] = i ? "one" : "zero";
  }
  s.self = &s;
  struct S *p = &s;
  printf("%d %s %s\n", p->m[1][2], p->names[0], p->self->self->names[1]);
  int *r = p->m[1];
  printf("%d %d\n", r[0], *(r + 2));
  int x = 3;
  printf("%d\n", x);
  char *cs[] = {"a", "bb", "ccc"};
  char **pp = cs;
  pp++;
  printf("%s %s %c\n", *pp, pp[1], pp[1][0]);
  int d[2][2][2] = {{{1, 2}, {3, 4}}, {{5, 6}, {7, 8}}};
  printf("%d %d\n", d[1][0][1], *(*(*(d + 1) + 1) + 1));
  int *f = &d[0][0][0];
  printf("%d\n", f[5]);
  return 0;
}
