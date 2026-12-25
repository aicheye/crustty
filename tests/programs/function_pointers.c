#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int (*Operation)(int, int);
typedef void Visitor(void *item);

struct button { const char *name; void (*press)(struct button *self); int n; };

int add(int a, int b) { return a + b; }
int mul(int a, int b) { return a * b; }

int fold(const int a[], int n, int start, int (*f)(int, int)) {
  for (int i = 0; i < n; i++) start = f(start, a[i]);
  return start;
}

void map(void *a, size_t n, size_t size, void (*f)(void *)) {
  for (size_t i = 0; i < n; i++) f((char *)a + i * size);
}
void square(void *x) { *(int *)x *= *(int *)x; }
void halve(void *x) { *(double *)x /= 2; }

void press(struct button *self) { self->n++; }

Operation pick(char op) { return op == '+' ? add : mul; }
int (*pick_again(char op))(int, int) { return pick(op); }

int compare_ints(const void *a, const void *b) {
  int x = *(const int *)a, y = *(const int *)b;
  return x < y ? -1 : x > y;
}
int compare_words(const void *a, const void *b) {
  return strcmp(*(char *const *)a, *(char *const *)b);
}

int main(void) {
  int a[] = {5, 3, 9, 1, 7};
  int n = sizeof(a) / sizeof(a[0]);
  printf("%d %d\n", fold(a, n, 0, add), fold(a, n, 1, &mul));

  Operation ops[2] = {add, mul};
  for (int i = 0; i < 2; i++) printf("%d %d\n", ops[i](3, 4), (*ops[i])(5, 6));
  printf("%d %d\n", pick('+')(1, 2), pick_again('*')(3, 4));

  Visitor *visit = square;
  map(a, n, sizeof(int), visit);
  double d[] = {1, 2.5};
  map(d, 2, sizeof(double), halve);
  printf("%d %.2f\n", a[2], d[1]);

  qsort(a, n, sizeof(int), compare_ints);
  for (int i = 0; i < n; i++) printf("%d ", a[i]);
  printf("\n");
  int key = 49;
  int *found = bsearch(&key, a, n, sizeof(int), compare_ints);
  printf("%ld\n", found - a);
  key = 50;
  printf("%d\n", bsearch(&key, a, n, sizeof(int), compare_ints) == NULL);

  char *words[] = {"pear", "apple", "fig"};
  qsort(words, 3, sizeof(char *), compare_words);
  printf("%s %s %s\n", words[0], words[1], words[2]);

  struct button b = {.name = "ok", .press = press};
  b.press(&b);
  (b.press)(&b);
  printf("%s %d\n", b.name, b.n);

  int (*f)(int, int) = NULL;
  if (!f) f = add;
  printf("%d %d %zu\n", f == add, f != mul, sizeof f);
  size_t (*length)(const char *) = strlen;
  printf("%zu\n", length("four"));
  return 0;
}
