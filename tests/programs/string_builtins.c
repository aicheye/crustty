#include <stdio.h>
#include <stdlib.h>
#include <string.h>
struct P {
  int x;
  char n[6];
};
int main() {
  char b[20];
  strcpy(b, "ab");
  strcat(b, "cd");
  printf("%s %d %d\n", b, (int)strlen(b), strcmp(b, "abcd"));
  printf("%d\n", strcmp("a", "b") < 0);
  int z[4];
  memset(z, 0, sizeof(z));
  printf("%d\n", z[3]);
  int y[4];
  z[2] = 9;
  memcpy(y, z, sizeof(z));
  printf("%d\n", y[2]);
  struct P *p = calloc(2, sizeof(struct P));
  strcpy(p[1].n, "yo");
  printf("%d %s\n", p[1].x, p[1].n);
  puts("line");
  putchar('Q');
  putchar('\n');
  printf("%d\n", abs(-4));
  free(p);
  return 0;
}
