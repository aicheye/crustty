#include <stdio.h>
#include <stdlib.h>
int sum(int m[][3], int n) {
  int s = 0;
  for (int i = 0; i < n; i++)
    for (int j = 0; j < 3; j++)
      s += m[i][j];
  return s;
}
int main() {
  int m[2][3];
  for (int i = 0; i < 2; i++)
    for (int j = 0; j < 3; j++)
      m[i][j] = i * 3 + j;
  printf("%d %d\n", m[1][2], m[0][1]);
  printf("%d %d\n", (int)sizeof(m), (int)sizeof(m[0]));
  printf("%d\n", sum(m, 2));
  return 0;
}
