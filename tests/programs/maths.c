#include <math.h>
#include <stdio.h>

#define EPSILON 0.0001

double newton(double (*f)(double), double (*df)(double), double x) {
  while (fabs(f(x)) > EPSILON) x = x - f(x) / df(x);
  return x;
}

double bisect(double a, double b, double (*f)(double)) {
  double m = (a + b) / 2;
  while (fabs(b - a) > EPSILON) {
    if (f(a) * f(m) <= 0) b = m;
    else a = m;
    m = (a + b) / 2;
  }
  return m;
}

double g(double x) { return x - cos(x); }
double dg(double x) { return 1 + sin(x); }

int main(void) {
  printf("%g %g %g %g\n", sqrt(2), pow(2, 10), exp(1), log(10));
  printf("%g %g %g %g\n", sin(1), cos(1), tan(1), log10(1000));
  printf("%g %g %g %g\n", asin(1), acos(0.5), atan(1), atan2(1, -1));
  printf("%g %g %g %g\n", floor(-1.5), ceil(-1.5), round(2.5), trunc(-2.7));
  printf("%g %g %g %g\n", fmod(7.5, 2), hypot(3, 4), cbrt(27), log2(8));
  printf("%g %g %g\n", fmin(1, 2), fmax(1, 2), fabs(-3.5));
  printf("%.4f %.4f\n", newton(g, dg, 1), bisect(0, 2, g));
  printf("%.10f %f\n", M_PI, sqrtf(2.0f));
  printf("%d %d\n", isnan(sqrt(-1)) != 0, isinf(1 / 0.0) != 0);
  printf("%f\n", bisect(1, 4, sin));
  return 0;
}
