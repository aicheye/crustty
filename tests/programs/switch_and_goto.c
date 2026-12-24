#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int f(int c) {
  switch (c) {
  case 1:
  case 2:
    return 10;
  case 'x':
    return 20;
  default:
    return 30;
  case -1:
    return 40;
  }
}
int main() {
  printf("%d %d %d %d %d\n", f(1), f(2), f('x'), f(9), f(-1));
  for (int i = 0; i < 3; i++) {
    switch (i) {
    case 0: {
      int t = i + 5;
      printf("%d ", t);
      break;
    }
    case 1:
      goto end;
    default:
      printf("never ");
    }
  }
end:
  printf("end\n");
  int n = 0;
loop : {
  int q = n;
  n = q + 1;
}
  if (n < 3)
    goto loop;
  printf("%d\n", n);
  return 0;
}
