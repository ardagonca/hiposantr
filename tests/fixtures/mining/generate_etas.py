#!/usr/bin/env python3
"""Labelled synthetic ETAS + Poisson catalogue for the M5 acceptance test.

Kernel and parameters: Zaliapin & Ben-Zion (2013), JGR 118, supporting information D.1-D.3:
  g = K (t+c)^-p 10^(alpha (m-m0)) (x^2+y^2+d)^-q
  mu=0.003 /km^2/yr, b=alpha=1, K=0.007, c=1e-5 yr, p=1.1, q=1.7, d=30 km^2, 500x500 km.
The paper prints exp(alpha (m-m0)); its 25 % background share only follows with base 10.

Project choices, not from the paper: m0=2.0, Mmax=7.0, seed, period lengths, and detection
below Mc falling linearly to zero at Mc-0.5.
"""

import csv
import math
import random
from pathlib import Path

SEED = 20260206
MU, B, K, C, P, Q, D, SIZE = 0.003, 1.0, 0.007, 1e-5, 1.1, 1.7, 30.0, 500.0
M0, MMAX = 2.0, 7.0
# (name, start year, end year, true Mc)
PERIODS = [("p1", 0.0, 100.0, 4.5), ("p2", 100.0, 101.5, 2.5)]
END = PERIODS[-1][2]

rng = random.Random(SEED)


def poisson(mean):
    n, t = 0, rng.expovariate(1.0)
    while t < mean:
        n, t = n + 1, t + rng.expovariate(1.0)
    return n


def magnitude():
    span = 1.0 - 10.0 ** (-B * (MMAX - M0))
    continuous = M0 - 0.05 - math.log10(1.0 - rng.random() * span) / B
    return max(M0, round(continuous, 1))


# Integrals of the time and space kernels over all time and the whole plane.
MEAN = K * C ** (1 - P) / (P - 1) * math.pi * D ** (1 - Q) / (Q - 1)

events = []  # (year, x, y, magnitude, cluster)
for cluster in range(poisson(MU * SIZE * SIZE * END)):
    events.append((rng.random() * END, rng.random() * SIZE, rng.random() * SIZE, magnitude(), cluster))
i = 0
while i < len(events):
    t, x, y, m, cluster = events[i]
    i += 1
    for _ in range(poisson(MEAN * 10.0 ** (B * (m - M0)))):
        dt = C * ((1.0 - rng.random()) ** (-1.0 / (P - 1)) - 1.0)
        r = math.sqrt(D * ((1.0 - rng.random()) ** (-1.0 / (Q - 1)) - 1.0))
        angle = rng.random() * 2.0 * math.pi
        if t + dt < END:
            events.append((t + dt, x + r * math.cos(angle), y + r * math.sin(angle), magnitude(), cluster))

events.sort()
print("all events:", len(events))
with open(Path(__file__).resolve().parent / "etas.csv", "w", newline="\n") as out:
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(["period", "t_yr", "x_km", "y_km", "mag", "cluster"])
    for name, start, end, mc in PERIODS:
        kept = above = 0
        for t, x, y, m, cluster in events:
            if not (start <= t < end and 0 <= x <= SIZE and 0 <= y <= SIZE):
                continue
            if rng.random() >= 1.0 - (mc - m) / 0.5:
                continue
            writer.writerow([name, f"{t:.10f}", f"{x:.3f}", f"{y:.3f}", f"{m:.1f}", cluster])
            kept += 1
            above += m >= mc
        print(name, "kept", kept, "at or above Mc", above)
