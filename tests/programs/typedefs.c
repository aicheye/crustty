#include <stdio.h>
#include <stdlib.h>

typedef int Number;
typedef Number Count, *CountPtr;
typedef char Name[8];
typedef int Row[3];

typedef struct Node {
    Number value;
    struct Node *next;
} Node;

typedef struct {
    int x, y;
} Point;

typedef struct Tree Tree;
struct Tree {
    int key;
    Tree *left, *right;
};

typedef struct {
    Name name;
    Point corners[2];
    struct {
        int r;
        int g;
    } color;
} Shape;

struct Pair {
    int a;
    int b;
} global_pair = {8, 9};

Node *push(Node *head, Number value) {
    Node *node = (Node *)malloc(sizeof(Node));
    node->value = value;
    node->next = head;
    return node;
}

Point add(Point a, Point b) {
    Point sum = {a.x + b.x, a.y + b.y};
    return sum;
}

int sum_row(Row row) { return row[0] + row[1] + row[2]; }

int main(void) {
    Point origin = {0}, unit = {1, 2};
    Node *list = NULL;
    for (Count i = 0; i < 3; i++) {
        list = push(list, i * i);
    }
    while (list != NULL) {
        Node *next = list->next;
        printf("%d ", list->value);
        free(list);
        list = next;
    }
    printf("\n");

    Point p = add(origin, unit);
    printf("%d %d\n", p.x, p.y);

    Row grid[2] = {{1, 2, 3}, {4, 5, 6}};
    printf("%d %d %d\n", grid[1][2], sum_row(grid[1]), (int)sizeof(grid));

    Tree leaf = {1, NULL, NULL};
    Tree root = {2, &leaf, NULL};
    printf("%d\n", root.left->key);

    Shape s = {"box", {{1, 2}, {3, 4}}, {5, 6}};
    printf("%s %d %d\n", s.name, s.corners[1].y, s.color.g);

    Number n = 5;
    CountPtr ptr = &n;
    *ptr += 1;
    printf("%d %d\n", n, global_pair.b);

    {
        typedef char Number;
        Number c = 'z';
        printf("%c %d\n", c, (int)sizeof(Number));
    }
    int Count = 3; /* a variable can hide a typedef */
    int product = Count * n;
    printf("%d %d\n", product, (int)sizeof(Number));

    struct Local {
        int only;
    } local = {11};
    printf("%d\n", local.only);
    return 0;
}
