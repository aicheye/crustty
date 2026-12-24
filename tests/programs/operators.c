#include <stdio.h>
#include <stdlib.h>
int main() {
  int x = 12;
  x &= 10;
  printf("%d\n", x);
  x |= 5;
  printf("%d\n", x);
  x ^= 3;
  x <<= 2;
  printf("%d\n", x);
  x >>= 1;
  printf("%d\n", x);
  printf("%d\n", 0xFF);
  printf("%d\n", 010);
  int i;
  i = (1, 2);
  printf("%d\n", i);
  char c = 'A';
  switch (c) {
  case 65:
    printf("A65\n");
    break;
  }
  switch (65) {
  case 'A':
    printf("65A\n");
    break;
  }
  int *p = 0;
  if (p == 0)
    printf("null\n");
  if (!p)
    printf("null2\n");
  printf("%d\n", (int)sizeof x);
  printf("%d\n", 5 > 3 == 1);
  printf("%c%c\n", '\x41', '\t' == '\t' ? 'y' : 'n');
  return 0;
}
