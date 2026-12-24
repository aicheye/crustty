#include <stdio.h>
#include <stdlib.h>
void alloc(int **p, int n) {
  *p = malloc(n * sizeof(int));
  for (int i = 0; i < n; i++)
    (*p)[i] = i + 1;
}
int main() {
  int *a = NULL;
  alloc(&a, 3);
  printf("%d\n", a[2]);
  int **m = malloc(2 * sizeof(int *));
  m[0] = a;
  m[1] = malloc(4);
  m[1][0] = 9;
  printf("%d %d\n", m[0][1], m[1][0]);
  int x = 1, y = 2;
  int *ps[2];
  ps[0] = &x;
  ps[1] = &y;
  *ps[1] = 7;
  printf("%d\n", y);
  free(m[1]);
  free(m);
  free(a);
  return 0;
}
