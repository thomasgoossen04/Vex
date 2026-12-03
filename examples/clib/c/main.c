/* Calls the Vex library `geom` through the generated `geom.h` (see src/lib.vx). */
#include <stdio.h>
#include <stdlib.h>
#include "geom.h"

int main(void) {
    geom_Point a = { 0, 0 }, b = { 3, 4 };
    printf("euclidean %.1f manhattan %.1f\n", geom_distance(a, b, geom_Metric_Euclidean), geom_distance(a, b, geom_Metric_Manhattan));

    geom_Polygon* tri = calloc(1, geom_polygon_size());
    geom_polygon_push(tri, (geom_Point){ 0, 0 });
    geom_polygon_push(tri, (geom_Point){ 4, 0 });
    geom_polygon_push(tri, (geom_Point){ 0, 3 });
    printf("triangle area %.1f\n", geom_polygon_area(tri));
    free(tri);
    return 0;
}
