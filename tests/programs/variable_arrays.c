#include <stdio.h>
#include <stdlib.h>

int sum(int rows, int cols, int m[rows][cols]) {
  int total = 0;
  for (int i = 0; i < rows; i++)
    for (int j = 0; j < cols; j++) total += m[i][j];
  return total;
}
int first(int n, int a[static n]) { return a[n - 1]; }
void print_row(int (*row)[3]) {
  printf("%d %d %d %zu\n", (*row)[0], (*row)[1], (*row)[2], sizeof *row);
}

typedef int Row[3];

struct vector { int length; double data[]; };

int main(void) {
  int n = 4;
  double s[n];
  for (int i = 0; i < n; i++) s[i] = i / 2.0;
  printf("%.1f %zu\n", s[3], sizeof s);
  int grid[n][n + 1];
  for (int i = 0; i < n; i++)
    for (int j = 0; j <= n; j++) grid[i][j] = i * j;
  printf("%d %zu\n", sum(n, n + 1, grid), sizeof grid[0]);
  printf("%d\n", first(3, grid[2]));
  for (int size = 1; size < 4; size++) {
    char text[size];
    printf("%zu ", sizeof(text));
  }
  printf("\n");

  int rows[2][3] = {{1, 2, 3}, {4, 5, 6}};
  int (*x)[3] = rows;
  print_row(x + 1);
  Row *r = rows;
  print_row(r);
  Row *heap = malloc(2 * sizeof(Row));
  heap[1][2] = 8;
  printf("%d\n", heap[1][2]);
  free(heap);

  struct vector *v = malloc(sizeof(struct vector) + 3 * sizeof(double));
  v->length = 3;
  for (int i = 0; i < v->length; i++) v->data[i] = i * 1.5;
  printf("%zu %.1f\n", sizeof(struct vector), v->data[2]);
  v = realloc(v, sizeof(struct vector) + 5 * sizeof(double));
  v->data[4] = 9;
  printf("%.1f %.1f\n", v->data[2], v->data[4]);
  free(v);
  return 0;
}
