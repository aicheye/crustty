#include <assert.h>
#include <stdio.h>
#pragma once
#ifndef SIZE
#define SIZE 4
#endif
#define DEBUG
#define VERSION 3
#define MAX(a, b) ((a) > (b) ? (a) : (b))

#if VERSION >= 2 && defined(DEBUG)
#define MODE "new"
#elif VERSION == 1
#define MODE "old"
#else
#error "no version"
#endif

#ifdef MISSING
this is not C
#else
int f(void) { return 1; }
#endif

#if 0
'
#endif

int main(void) {
  assert(SIZE == 4);
  assert(MAX(1, 2) == 2 && "message");
#ifdef DEBUG
  printf("%s %d\n", MODE, f());
#endif
#undef DEBUG
#if !defined DEBUG
  printf("off\n");
#endif
  return 0;
}
