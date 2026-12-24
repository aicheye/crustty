#include <stdio.h>
#include <stdlib.h>
int main() {
  int x = 1;
  int *p = &x;
  {
    int x = 2;
    *p = 5;
    printf("%d\n", x);
  }
  printf("%d\n", x);
  return 0;
}
