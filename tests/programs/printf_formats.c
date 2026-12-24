#include <stdio.h>
#include <stdlib.h>
int main() {
  printf("[%5d][%-5d][%05d][%+d][%x][%X][%#x][%o]\n", 42, 42, 42, 42, 255, 255,
         255, 8);
  printf("[%8s][%-8s][%.2s][%3c]\n", "abc", "abc", "abc", 'z');
  printf("%i %u\n", -3, 7);
  printf("a\\nb %%\n");
  int n = printf("four\n");
  printf("%d\n", n);
  printf("[%*d]\n", 6, 42);
  printf("[%.3d]\n", 7);
  return 0;
}
