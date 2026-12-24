#include <stdio.h>
#include <stdlib.h>
int main() {
  int i;
  for (i = 0; i < 3; i++)
    ;
  printf("%d\n", i);
  while (i-- > 0)
    continue;
  printf("%d\n", i);
  do
    i++;
  while (i < 5);
  printf("%d\n", i);
  for (;;) {
    if (++i > 8)
      break;
  }
  printf("%d\n", i);
  for (int k = 0; k < 4; k++) {
    switch (k) {
    case 1:
      continue;
    case 2:
      break;
    default:
      printf("%d", k);
    }
    printf(".");
  }
  printf("\n");
  return 0;
}
