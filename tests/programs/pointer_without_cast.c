#include <stdio.h>
#include <stdlib.h>
int main() {
  int *p;
  p = malloc(8);
  p[0] = 1;
  p[1] = 2;
  printf("%d %d\n", p[0], *(p + 1));
  p++;
  printf("%d\n", *p);
  p--;
  free(p);
  return 0;
}
