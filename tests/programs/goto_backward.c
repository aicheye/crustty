#include <stdio.h>
#include <stdlib.h>
int main() {
  int i = 0;
again:
  i++;
  if (i < 3)
    goto again;
  printf("%d\n", i);
  for (int a = 0; a < 3; a++) {
    for (int b = 0; b < 3; b++) {
      if (b == 1)
        goto next;
      printf("%d%d ", a, b);
    }
  next:;
  }
  printf("\n");
  while (1) {
    if (i > 10)
      goto out;
    i++;
  }
out:
  printf("%d\n", i);
  return 0;
}
