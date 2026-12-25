#include <stdio.h>
#include <stdlib.h>
#include <time.h>

void stop(int depth) {
  if (depth == 0) {
    printf("bye\n");
    exit(0);
  }
  stop(depth - 1);
}

int main(int argc, char *argv[]) {
  printf("%d %d\n", argc, argv[argc] == NULL);
  if (time(NULL) < 0) return EXIT_FAILURE;
  stop(3);
  printf("not reached\n");
  return EXIT_SUCCESS;
}
