#include <stdio.h>
#include <stdlib.h>
void f(void *p, int n) {
  int *q = (int *)p;
  q[0] = n;
}
int main() {
  int x = 0;
  f(&x, 3);
  printf("%d\n", x);
  return 0;
}
