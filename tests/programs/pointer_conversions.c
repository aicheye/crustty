#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct Point {
    int x;
    int y;
};

int first(const int *values) { return values[0]; }
int corner(int grid[][2]) { return grid[1][1]; }
void *identity(void *p) { return p; }

int main(void) {
    int numbers[3] = {1, 2, 3};
    const int *view = numbers;
    int grid[2][2] = {{1, 2}, {3, 4}};
    printf("%d %d %d\n", first(numbers), first(view + 1), corner(grid));

    void *any = numbers;
    int *back = any;
    int *same = identity(&numbers[2]);
    printf("%d %d\n", back[1], *same);

    int *none = 0;
    int *chosen = numbers[0] ? numbers : NULL;
    none = NULL;
    printf("%d %d\n", none == NULL, *chosen);

    char *bytes = (char *)numbers;
    printf("%d\n", bytes[4]);

    struct Point p = {1, 2}, q;
    struct Point *points[2] = {&p, 0};
    q = *points[0];
    printf("%d %d\n", q.x, points[1] == NULL);

    char text[4];
    char *copy = strcpy(text, "abc");
    char **words = malloc(2 * sizeof(char *));
    words[0] = copy;
    words[1] = "xyz";
    printf("%s %s\n", words[0], words[1]);
    free(words);
    return 0;
}
