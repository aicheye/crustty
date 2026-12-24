#include <stdio.h>
#include <stdlib.h>
int counter;
int table[3] = {4, 5, 6};
char *name = "glob";
const int MAX = 7;
void inc(void) { counter++; }
int main() {
  inc();
  inc();
  int counter2 = counter;
  printf("%d %d %s %d %d\n", counter, table[1], name, MAX, counter2);
  {
    int counter = 9;
    printf("%d\n", counter);
  }
  return 0;
}
