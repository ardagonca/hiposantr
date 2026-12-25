#!/usr/bin/env python3
"""Independent reference data generator for deprem-dedektifi v1 mining tests.

Uses only the Python standard library with a fixed seed so all CSV inputs and
JSON expected outputs are deterministically reproducible.
"""

from __future__ import annotations

import csv
import json
import math
import random
from collections import Counter
from pathlib import Path

SEED = 20260206
DELTA_M = 0.1
LN10 = math.log(10.0)
LOG10_E = 1.0 / LN10
SECONDS_PER_DAY = 86400.0
SECONDS_PER_JULIAN_YEAR = 365.25 * SECONDS_PER_DAY
BASE_EPOCH_S = 1577836800.0  # 2020-01-01T00:00:00Z
REF_LAT = 38.0
REF_LON = 37.0
KM_PER_DEG_LAT = 111.32
KM_PER_DEG_LON = 111.32 * math.cos(math.radians(REF_LAT))

OUT_DIR = Path(__file__).resolve().parent
TURKEY_GEOJSON = OUT_DIR.parent / "turkey_2023_02_06_08.geojson"


def round1(x: float) -> float:
    return round(x, 1)


def to_tenth(m: float) -> int:
    return int(round(m * 10.0))


def xy_to_latlon(x_km: float, y_km: float) -> tuple[float, float]:
    lat = REF_LAT + y_km / KM_PER_DEG_LAT
    lon = REF_LON + x_km / KM_PER_DEG_LON
    return round(lat, 5), round(lon, 5)


# ---------------------------------------------------------------------------
# Core v1 mining formulas (from docs/madencilik.md)
# ---------------------------------------------------------------------------


def aki_utsu_b(mags: list[float], mc: float, delta_m: float = DELTA_M) -> dict:
    """Aki (1965) / Utsu (1965, 1966) MLE b-value and Shi & Bolt (1982) sigma_b."""
    mc_t = to_tenth(mc)
    sel = [m for m in mags if to_tenth(m) >= mc_t]
    n = len(sel)
    if n < 2:
        return {"n": n, "b": None, "sigma_b": None, "mean_mag": None}
    mean_m = sum(sel) / n
    denom = mean_m - (mc - delta_m / 2.0)
    if denom <= 0.0:
        return {"n": n, "b": None, "sigma_b": None, "mean_mag": mean_m}
    b_hat = LOG10_E / denom
    ss = sum((m - mean_m) ** 2 for m in sel)
    sigma_b = (LN10 * (b_hat ** 2) / math.sqrt(n * (n - 1))) * math.sqrt(ss)
    return {"n": n, "b": b_hat, "sigma_b": sigma_b, "mean_mag": mean_m}


def sample_class(n_complete: int) -> str:
    if n_complete < 50:
        return "yetersiz veri"
    if n_complete < 100:
        return "kaba tarama"
    if n_complete < 500:
        return "standart harita"
    return "yuksek kesinlik"


def mc_maxc(mags: list[float], correction: float = 0.2, delta_m: float = DELTA_M) -> dict:
    """MAXC + c (Wiemer & Wyss 2000; Woessner & Wiemer 2005; ZMAP7 calc_McMaxCurvature.m).
    Bins at 0.1 centers [m-0.05, m+0.05); ties broken by highest magnitude bin ('last').
    """
    if not mags:
        return {"mc": None, "mode_mag": None, "mode_count": 0, "tied_bins": []}
    counts = Counter(to_tenth(m) for m in mags)
    max_count = max(counts.values())
    tied = sorted(k / 10.0 for k, v in counts.items() if v == max_count)
    mode_mag = tied[-1]
    return {
        "mc": round1(mode_mag + correction),
        "mode_mag": mode_mag,
        "mode_count": max_count,
        "tied_bins": tied,
    }


def aki_utsu_b_from_counts(
    counts: dict[int, int],
    mc_t: int,
    delta_m: float = DELTA_M,
) -> dict:
    """Fast exact Aki-Utsu + Shi-Bolt from 0.1-binned counts."""
    n = 0
    s1 = 0.0
    s2 = 0.0
    for t, c in counts.items():
        if t >= mc_t:
            m = t / 10.0
            n += c
            s1 += c * m
            s2 += c * m * m
    if n < 2:
        return {"n": n, "b": None, "sigma_b": None, "mean_mag": None}
    mean_m = s1 / n
    mc = mc_t / 10.0
    denom = mean_m - (mc - delta_m / 2.0)
    if denom <= 0.0:
        return {"n": n, "b": None, "sigma_b": None, "mean_mag": mean_m}
    b_hat = LOG10_E / denom
    ss = max(0.0, s2 - n * mean_m * mean_m)
    sigma_b = (LN10 * (b_hat ** 2) / math.sqrt(n * (n - 1))) * math.sqrt(ss)
    return {"n": n, "b": b_hat, "sigma_b": sigma_b, "mean_mag": mean_m}


def mc_mbs(
    mags: list[float],
    delta_m: float = DELTA_M,
    min_n_step: int = 5,
    start_from_maxc_mode: bool = False,
) -> dict:
    """MBS (Cao & Gao 2002; Woessner & Wiemer 2005):
    6-point window [M_co, M_co+0.1, ..., M_co+0.5].
    Selects smallest M_co with |mean_b(M_co) - b(M_co)| <= sigma_b(M_co).
    """
    if len(mags) < 50:
        return {"mc": None, "status": "yetersiz veri"}
    counts = Counter(to_tenth(m) for m in mags)
    min_t = min(counts)
    max_t = max(counts)
    if start_from_maxc_mode:
        mode = mc_maxc(mags, correction=0.0)["mode_mag"]
        min_t = max(min_t, to_tenth(mode))

    b_by_t: dict[int, tuple[float, float, int]] = {}
    for t in range(min_t, max_t + 1):
        res = aki_utsu_b_from_counts(counts, t, delta_m=delta_m)
        if res["b"] is not None and res["sigma_b"] is not None and res["n"] >= min_n_step:
            b_by_t[t] = (res["b"], res["sigma_b"], res["n"])

    for t in range(min_t, max_t - 4):
        window = [t + k for k in range(6)]
        if all(w in b_by_t for w in window):
            b0, sig0, n0 = b_by_t[t]
            b_avg = sum(b_by_t[w][0] for w in window) / 6.0
            if abs(b_avg - b0) <= sig0:
                return {
                    "mc": round1(t / 10.0),
                    "status": "ok",
                    "b_at_mc": round(b0, 6),
                    "b_avg_6pt": round(b_avg, 6),
                    "sigma_b_at_mc": round(sig0, 6),
                    "n_at_mc": n0,
                }
    return {"mc": None, "status": "belirsiz"}


def mc_spec_dispatch(mags: list[float]) -> dict:
    """Follows docs/madencilik.md §1 sample thresholds:
    raw N < 30 -> None ('yetersiz veri'), 30..49 -> MAXC+0.2, N >= 50 -> MBS.
    """
    n = len(mags)
    if n < 30:
        return {"method": None, "mc": None, "status": "yetersiz veri"}
    if n < 50:
        r = mc_maxc(mags, correction=0.2)
        return {"method": "MAXC+0.2", "mc": r["mc"], "status": "ok", "details": r}
    r = mc_mbs(mags)
    return {"method": "MBS", "mc": r["mc"], "status": r["status"], "details": r}


def bootstrap_b_and_mc(
    mags: list[float],
    fixed_mc: float,
    n_boot: int,
    rng: random.Random,
) -> dict:
    """Independent second check via non-parametric bootstrap."""
    n = len(mags)
    b_samples: list[float] = []
    mc_maxc_samples: list[float] = []
    mc_mbs_samples: list[float] = []
    for _ in range(n_boot):
        sample = [mags[rng.randrange(n)] for _ in range(n)]
        br = aki_utsu_b(sample, fixed_mc)
        if br["b"] is not None:
            b_samples.append(br["b"])
        mr = mc_maxc(sample, correction=0.2)
        if mr["mc"] is not None:
            mc_maxc_samples.append(mr["mc"])
        if n >= 50:
            mbsr = mc_mbs(sample)
            if mbsr["mc"] is not None:
                mc_mbs_samples.append(mbsr["mc"])

    def summarize(vals: list[float]) -> dict:
        if not vals:
            return {"n_valid": 0, "mean": None, "std": None, "p025": None, "p975": None}
        sv = sorted(vals)
        mean = sum(sv) / len(sv)
        var = sum((v - mean) ** 2 for v in sv) / max(1, len(sv) - 1)
        p025 = sv[int(0.025 * (len(sv) - 1))]
        p975 = sv[int(0.975 * (len(sv) - 1))]
        return {
            "n_valid": len(sv),
            "mean": round(mean, 6),
            "std": round(math.sqrt(var), 6),
            "p025": round(p025, 6),
            "p975": round(p975, 6),
        }

    return {
        "n_boot": n_boot,
        "b_at_fixed_mc": summarize(b_samples),
        "mc_maxc_plus_0_2": summarize(mc_maxc_samples),
        "mc_mbs": summarize(mc_mbs_samples),
    }


def gr_loglinear_ols_b(mags: list[float], mc: float) -> dict:
    """Second independent check for b-value: OLS slope on log10(N >= M) vs M."""
    mc_t = to_tenth(mc)
    sel = [to_tenth(m) for m in mags if to_tenth(m) >= mc_t]
    if len(sel) < 10:
        return {"b_ols": None, "bins_used": 0}
    max_t = max(sel)
    xs: list[float] = []
    ys: list[float] = []
    for t in range(mc_t, max_t + 1):
        cnt = sum(1 for v in sel if v >= t)
        if cnt >= 5:
            xs.append(t / 10.0)
            ys.append(math.log10(cnt))
    if len(xs) < 2:
        return {"b_ols": None, "bins_used": len(xs)}
    mx = sum(xs) / len(xs)
    my = sum(ys) / len(ys)
    sxx = sum((x - mx) ** 2 for x in xs)
    sxy = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    slope = sxy / sxx
    return {"b_ols": round(-slope, 6), "bins_used": len(xs)}


R_FLOOR_KM = 1e-3  # 1 m floor for r_ij=0 (proje karari, docs/madencilik.md §2)


def zbz_all_pairs(
    events: list[dict],
    b: float,
    q: float = 0.5,
    d_f: float = 1.6,
) -> tuple[list[dict], list[dict]]:
    """Brute-force Zaliapin & Ben-Zion (2013) nearest-neighbour calculation.
    Uses Julian year (365.25 d), strictly earlier parents (t_i < t_j), and
    r_ij = max(r_raw, 1e-3 km) floor.
    """
    all_pairs: list[dict] = []
    nn_list: list[dict] = []
    for j, ej in enumerate(events):
        best = None
        for i, ei in enumerate(events):
            if ei["t_yr"] >= ej["t_yr"]:
                continue
            dt_yr = ej["t_yr"] - ei["t_yr"]
            dx = ej["x_km"] - ei["x_km"]
            dy = ej["y_km"] - ei["y_km"]
            r_km = max(math.hypot(dx, dy), R_FLOOR_KM)
            mi = ei["mag"]
            t_rescaled = dt_yr * (10.0 ** (-q * b * mi))
            r_rescaled = (r_km ** d_f) * (10.0 ** (-(1.0 - q) * b * mi))
            eta = t_rescaled * r_rescaled
            log10_eta = math.log10(eta) if eta > 0.0 else None
            rec = {
                "parent_id": ei["id"],
                "child_id": ej["id"],
                "dt_yr": dt_yr,
                "r_km": r_km,
                "T_ij": t_rescaled,
                "R_ij": r_rescaled,
                "eta_ij": eta,
                "log10_T_ij": math.log10(t_rescaled) if t_rescaled > 0.0 else None,
                "log10_R_ij": math.log10(r_rescaled) if r_rescaled > 0.0 else None,
                "log10_eta_ij": log10_eta,
            }
            all_pairs.append(rec)
            if best is None or eta < best["eta_ij"]:
                best = rec
        nn_list.append(
            {
                "event_id": ej["id"],
                "parent_id": best["parent_id"] if best else None,
                "dt_yr": best["dt_yr"] if best else None,
                "r_km": best["r_km"] if best else None,
                "T": best["T_ij"] if best else None,
                "R": best["R_ij"] if best else None,
                "eta": best["eta_ij"] if best else None,
                "log10_eta": best["log10_eta_ij"] if best else None,
            }
        )
    return nn_list, all_pairs


def find_bimodal_valley_log10_eta(log10_etas: list[float], bin_width: float = 0.5) -> dict:
    """Find valley between two modes of log10(eta) via histogram smoothing.
    Documented as a reference numerical rule because madencilik.md leaves the
    exact numerical valley estimator open (see PLAN.md 'Acik sorular').
    """
    vals = [v for v in log10_etas if v is not None]
    lo = math.floor(min(vals) / bin_width) * bin_width
    hi = math.ceil(max(vals) / bin_width) * bin_width
    n_bins = max(3, int(round((hi - lo) / bin_width)))
    counts = [0] * n_bins
    for v in vals:
        idx = min(n_bins - 1, max(0, int((v - lo) / bin_width)))
        counts[idx] += 1
    centers = [lo + (i + 0.5) * bin_width for i in range(n_bins)]
    # 3-point moving average for peak/valley detection
    smooth = []
    for i in range(n_bins):
        left = counts[i - 1] if i > 0 else counts[i]
        right = counts[i + 1] if i < n_bins - 1 else counts[i]
        smooth.append((left + 2.0 * counts[i] + right) / 4.0)
    peaks = [
        i
        for i in range(1, n_bins - 1)
        if smooth[i] >= smooth[i - 1] and smooth[i] >= smooth[i + 1] and smooth[i] > 0
    ]
    if len(peaks) < 2:
        return {
            "log10_eta0": None,
            "eta0": None,
            "status": "belirsiz",
            "bin_width": bin_width,
        }
    top2 = sorted(peaks, key=lambda i: smooth[i], reverse=True)[:2]
    p1, p2 = sorted(top2)
    valley_idx = min(range(p1, p2 + 1), key=lambda i: smooth[i])
    log10_eta0 = centers[valley_idx]
    return {
        "log10_eta0": round(log10_eta0, 4),
        "eta0": 10.0 ** log10_eta0,
        "status": "ok",
        "left_peak_log10_eta": round(centers[p1], 4),
        "right_peak_log10_eta": round(centers[p2], 4),
        "bin_width": bin_width,
    }


def gk_windows(mag: float) -> tuple[float, float]:
    """Gardner & Knopoff (1974) / van Stiphout et al. (2012, CORSSA) windows."""
    l_km = 10.0 ** (0.1238 * mag + 0.983)
    if mag < 6.5:
        t_days = 10.0 ** (0.5409 * mag - 0.547)
    else:
        t_days = 10.0 ** (0.032 * mag + 2.7389)
    return l_km, t_days


def gardner_knopoff(events: list[dict], skip_clustered_as_mainshock: bool = True) -> dict:
    """Gardner-Knopoff declustering per docs/madencilik.md §2:
    Descending by magnitude; each mainshock captures smaller events in
    [t_0, t_0 + T(M)] and 2D distance <= L(M).
    """
    order = sorted(range(len(events)), key=lambda i: (-events[i]["mag"], events[i]["t_utc_s"]))
    assigned_parent: dict[str, str | None] = {e["id"]: None for e in events}
    decisions: list[dict] = []

    for idx_m in order:
        em = events[idx_m]
        if skip_clustered_as_mainshock and assigned_parent[em["id"]] is not None:
            continue
        l_km, t_days = gk_windows(em["mag"])
        t_sec = t_days * SECONDS_PER_DAY
        for eo in events:
            if eo["id"] == em["id"]:
                continue
            dt_days = (eo["t_utc_s"] - em["t_utc_s"]) / SECONDS_PER_DAY
            r_km = math.hypot(eo["x_km"] - em["x_km"], eo["y_km"] - em["y_km"])
            is_smaller = eo["mag"] < em["mag"]
            in_time = 0.0 <= (eo["t_utc_s"] - em["t_utc_s"]) <= t_sec
            in_space = r_km <= l_km
            already_claimed = assigned_parent[eo["id"]] is not None
            captured = is_smaller and in_time and in_space and not already_claimed
            if captured:
                assigned_parent[eo["id"]] = em["id"]
            decisions.append(
                {
                    "mainshock_id": em["id"],
                    "mainshock_mag": em["mag"],
                    "candidate_id": eo["id"],
                    "candidate_mag": eo["mag"],
                    "L_km": round(l_km, 6),
                    "T_days": round(t_days, 6),
                    "dt_days": round(dt_days, 6),
                    "r_km": round(r_km, 6),
                    "is_smaller": is_smaller,
                    "in_time_window": in_time,
                    "in_space_window": in_space,
                    "already_claimed": already_claimed,
                    "captured": captured,
                }
            )
    clustered_ids = sorted(eid for eid, pid in assigned_parent.items() if pid is not None)
    mainshock_ids = sorted(eid for eid, pid in assigned_parent.items() if pid is None)
    return {
        "assigned_parent": assigned_parent,
        "clustered_ids": clustered_ids,
        "mainshock_ids": mainshock_ids,
        "decisions": decisions,
    }


def compute_f1(true_clustered: set[str], pred_clustered: set[str]) -> dict:
    tp = len(true_clustered & pred_clustered)
    fp = len(pred_clustered - true_clustered)
    fn = len(true_clustered - pred_clustered)
    prec = tp / (tp + fp) if (tp + fp) > 0 else 0.0
    rec = tp / (tp + fn) if (tp + fn) > 0 else 0.0
    f1 = (2.0 * prec * rec / (prec + rec)) if (prec + rec) > 0 else 0.0
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": round(prec, 6),
        "recall": round(rec, 6),
        "f1": round(f1, 6),
    }


# ---------------------------------------------------------------------------
# Synthetic catalogue generators
# ---------------------------------------------------------------------------


def sample_gr_mag(rng: random.Random, b: float, mc: float, delta_m: float = DELTA_M) -> float:
    u = rng.random()
    while u >= 1.0 - 1e-12:
        u = rng.random()
    m_cont = (mc - delta_m / 2.0) - math.log(1.0 - u) / (b * LN10)
    return max(mc, round1(m_cont))


def generate_gr_catalogue(
    rng: random.Random,
    prefix: str,
    b_true: float,
    mc_true: float,
    n_complete: int,
    n_incomplete: int,
) -> list[dict]:
    """Generate a synthetic catalogue with n_complete GR events (M >= mc_true)
    and n_incomplete rolled-off events below mc_true so MAXC+0.2 and MBS recover mc_true.
    """
    mags: list[float] = [sample_gr_mag(rng, b_true, mc_true) for _ in range(n_complete)]
    # Sub-Mc incomplete tail peaking near mc_true - 0.2 so MAXC + 0.2 ~= mc_true
    sub_bins = [round1(mc_true - 0.1 * k) for k in range(1, 9)]
    # Bell-like weights peaking at mc_true - 0.2
    weights = [0.65, 1.0, 0.55, 0.30, 0.18, 0.10, 0.05, 0.02]
    total_w = sum(weights)
    cdf = []
    acc = 0.0
    for w in weights:
        acc += w / total_w
        cdf.append(acc)
    for _ in range(n_incomplete):
        u = rng.random()
        chosen = sub_bins[-1]
        for b_val, c_val in zip(sub_bins, cdf):
            if u <= c_val:
                chosen = b_val
                break
        mags.append(chosen)

    rng.shuffle(mags)
    events: list[dict] = []
    span_yr = 5.0
    times_yr = sorted(rng.random() * span_yr for _ in range(len(mags)))
    for idx, (t_yr, m) in enumerate(zip(times_yr, mags), start=1):
        x_km = round(rng.uniform(-100.0, 100.0), 3)
        y_km = round(rng.uniform(-100.0, 100.0), 3)
        lat, lon = xy_to_latlon(x_km, y_km)
        events.append(
            {
                "id": f"{prefix}_{idx:04d}",
                "t_utc_s": round(BASE_EPOCH_S + t_yr * SECONDS_PER_JULIAN_YEAR, 3),
                "t_yr": round(t_yr, 8),
                "x_km": x_km,
                "y_km": y_km,
                "lat": lat,
                "lon": lon,
                "depth_km": round(rng.uniform(5.0, 20.0), 2),
                "mag": m,
                "mag_type": "mw",
                "source": "synthetic",
            }
        )
    return events


def generate_case_c(rng: random.Random) -> tuple[list[dict], dict[str, dict]]:
    """Small background + aftershock catalogue (N=120) with known true parents."""
    b_true = 1.0
    mc_true = 2.5
    raw_events: list[dict] = []

    # 1) 60 Poisson background events over 5 years in [-150, 150] km
    for k in range(60):
        t_yr = rng.uniform(0.0, 5.0)
        x_km = rng.uniform(-150.0, 150.0)
        y_km = rng.uniform(-150.0, 150.0)
        m = min(4.6, sample_gr_mag(rng, b_true, mc_true))
        raw_events.append(
            {
                "tag": f"bg_{k+1:03d}",
                "t_yr": t_yr,
                "x_km": x_km,
                "y_km": y_km,
                "depth_km": round(rng.uniform(5.0, 20.0), 2),
                "mag": m,
                "true_parent_tag": None,
                "true_role": "background",
            }
        )

    # 2) Two well-separated mainshocks + 30 aftershocks each (62 clustered events? No: 2 mainshocks + 58 aftershocks = 60)
    mainshocks = [
        {"tag": "ms_1", "t_yr": 1.2, "x_km": -60.0, "y_km": -40.0, "mag": 6.2, "n_aft": 32},
        {"tag": "ms_2", "t_yr": 3.4, "x_km": 70.0, "y_km": 50.0, "mag": 5.6, "n_aft": 26},
    ]
    for ms in mainshocks:
        raw_events.append(
            {
                "tag": ms["tag"],
                "t_yr": ms["t_yr"],
                "x_km": ms["x_km"],
                "y_km": ms["y_km"],
                "depth_km": 12.0,
                "mag": ms["mag"],
                "true_parent_tag": None,
                "true_role": "mainshock",
            }
        )
        for a in range(ms["n_aft"]):
            # Omori-like short delay: 0.05 to 18 days after mainshock
            dt_days = 0.05 * ((360.0) ** rng.random())
            dt_yr = dt_days / 365.25
            # Tight spatial cluster: 0.5 to 8 km from mainshock
            angle = rng.uniform(0.0, 2.0 * math.pi)
            dist = rng.uniform(0.5, 8.0)
            m_aft = min(round1(ms["mag"] - 0.8), sample_gr_mag(rng, b_true, mc_true))
            raw_events.append(
                {
                    "tag": f"{ms['tag']}_aft_{a+1:02d}",
                    "t_yr": ms["t_yr"] + dt_yr,
                    "x_km": ms["x_km"] + dist * math.cos(angle),
                    "y_km": ms["y_km"] + dist * math.sin(angle),
                    "depth_km": round(rng.uniform(7.0, 16.0), 2),
                    "mag": m_aft,
                    "true_parent_tag": ms["tag"],
                    "true_role": "aftershock",
                }
            )

    # Sort chronologically and assign stable IDs
    raw_events.sort(key=lambda e: e["t_yr"])
    tag_to_id: dict[str, str] = {}
    for idx, e in enumerate(raw_events, start=1):
        tag_to_id[e["tag"]] = f"c_{idx:04d}"

    events: list[dict] = []
    ground_truth: dict[str, dict] = {}
    for e in raw_events:
        eid = tag_to_id[e["tag"]]
        x_km = round(e["x_km"], 3)
        y_km = round(e["y_km"], 3)
        lat, lon = xy_to_latlon(x_km, y_km)
        events.append(
            {
                "id": eid,
                "t_utc_s": round(BASE_EPOCH_S + e["t_yr"] * SECONDS_PER_JULIAN_YEAR, 3),
                "t_yr": round(e["t_yr"], 8),
                "x_km": x_km,
                "y_km": y_km,
                "lat": lat,
                "lon": lon,
                "depth_km": e["depth_km"],
                "mag": e["mag"],
                "mag_type": "mw",
                "source": "synthetic",
            }
        )
        ground_truth[eid] = {
            "true_role": e["true_role"],
            "true_parent_id": tag_to_id[e["true_parent_tag"]] if e["true_parent_tag"] else None,
            "is_clustered": e["true_role"] == "aftershock",
        }
    return events, ground_truth


def generate_case_d() -> list[dict]:
    """Hand-checkable 6-event catalogue exercising:
    - both GK T(M) branches (M=6.8 >= 6.5 and M=5.2 < 6.5)
    - pre-mainshock event (not captured by GK [t0, t0+T(M)])
    - in-window aftershock, out-of-distance event, and out-of-time event
    - exact clean coordinates for easy manual verification of T_ij, R_ij, eta_ij.
    """
    specs = [
        # (id, t_days_from_0, x_km, y_km, depth_km, mag)
        ("d_01", 0.0, 0.0, 0.0, 10.0, 4.0),       # before M6.8 mainshock
        ("d_02", 10.0, 10.0, 0.0, 12.0, 6.8),     # mainshock 1 (M >= 6.5 branch)
        ("d_03", 12.0, 15.0, 0.0, 11.0, 4.5),     # 2 days, 5 km -> inside M6.8 GK window
        ("d_04", 20.0, 200.0, 0.0, 14.0, 4.2),    # 10 days, 190 km -> outside M6.8 L(6.8)=66.8 km
        ("d_05", 50.0, 200.0, 5.0, 13.0, 5.2),    # mainshock 2 (M < 6.5 branch), far from d_02
        ("d_06", 60.0, 204.0, 8.0, 12.0, 3.8),    # 10 days, 5 km from d_05 -> inside M5.2 GK window
    ]
    events: list[dict] = []
    for eid, t_days, x_km, y_km, depth_km, mag in specs:
        t_yr = t_days / 365.25
        lat, lon = xy_to_latlon(x_km, y_km)
        events.append(
            {
                "id": eid,
                "t_utc_s": round(BASE_EPOCH_S + t_days * SECONDS_PER_DAY, 3),
                "t_yr": round(t_yr, 10),
                "x_km": x_km,
                "y_km": y_km,
                "lat": lat,
                "lon": lon,
                "depth_km": depth_km,
                "mag": mag,
                "mag_type": "mw",
                "source": "synthetic",
            }
        )
    return events


def generate_case_e(rng: random.Random) -> list[dict]:
    """Insufficient-data catalogue: raw N = 25 (< 30)."""
    events: list[dict] = []
    times_yr = sorted(rng.random() * 1.0 for _ in range(25))
    for idx, t_yr in enumerate(times_yr, start=1):
        x_km = round(rng.uniform(-30.0, 30.0), 3)
        y_km = round(rng.uniform(-30.0, 30.0), 3)
        lat, lon = xy_to_latlon(x_km, y_km)
        events.append(
            {
                "id": f"e_{idx:04d}",
                "t_utc_s": round(BASE_EPOCH_S + t_yr * SECONDS_PER_JULIAN_YEAR, 3),
                "t_yr": round(t_yr, 8),
                "x_km": x_km,
                "y_km": y_km,
                "lat": lat,
                "lon": lon,
                "depth_km": round(rng.uniform(5.0, 18.0), 2),
                "mag": sample_gr_mag(rng, 1.0, 2.5),
                "mag_type": "mw",
                "source": "synthetic",
            }
        )
    return events


# ---------------------------------------------------------------------------
# IO helpers
# ---------------------------------------------------------------------------

CSV_FIELDS = [
    "id",
    "t_utc_s",
    "t_yr",
    "x_km",
    "y_km",
    "lat",
    "lon",
    "depth_km",
    "mag",
    "mag_type",
    "source",
]


def write_csv(path: Path, events: list[dict]) -> None:
    with path.open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=CSV_FIELDS)
        w.writeheader()
        for e in events:
            w.writerow({k: e[k] for k in CSV_FIELDS})


def write_json(path: Path, data: dict) -> None:
    with path.open("w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def analyze_gr_case(
    events: list[dict],
    b_true: float,
    mc_true: float,
    rng: random.Random,
) -> dict:
    mags = [e["mag"] for e in events]
    maxc_res = mc_maxc(mags, correction=0.2)
    mbs_res = mc_mbs(mags)
    b_at_true = aki_utsu_b(mags, mc_true)
    b_at_mbs = aki_utsu_b(mags, mbs_res["mc"]) if mbs_res["mc"] is not None else None
    b_at_maxc = aki_utsu_b(mags, maxc_res["mc"]) if maxc_res["mc"] is not None else None
    boot = bootstrap_b_and_mc(mags, mc_true, n_boot=300, rng=rng)
    ols = gr_loglinear_ols_b(mags, mc_true)
    return {
        "seed": SEED,
        "ground_truth": {"b_true": b_true, "mc_true": mc_true, "delta_m": DELTA_M},
        "n_total": len(events),
        "mc": {
            "maxc_plus_0_2": maxc_res,
            "mbs": mbs_res,
            "tolerance_abs_mc": 0.2,
        },
        "b_value_at_true_mc": {
            "n": b_at_true["n"],
            "sample_class": sample_class(b_at_true["n"]),
            "b": round(b_at_true["b"], 6),
            "sigma_b": round(b_at_true["sigma_b"], 6),
            "mean_mag": round(b_at_true["mean_mag"], 6),
            "abs_err_vs_true": round(abs(b_at_true["b"] - b_true), 6),
            "within_2sigma_of_true": abs(b_at_true["b"] - b_true) <= 2.0 * b_at_true["sigma_b"],
            "tolerance_formula_abs": 1e-6,
            "tolerance_sigma_b_abs": 1e-6,
        },
        "b_value_at_mbs_mc": (
            {
                "mc_used": mbs_res["mc"],
                "n": b_at_mbs["n"],
                "b": round(b_at_mbs["b"], 6),
                "sigma_b": round(b_at_mbs["sigma_b"], 6),
            }
            if b_at_mbs
            else None
        ),
        "b_value_at_maxc_mc": (
            {
                "mc_used": maxc_res["mc"],
                "n": b_at_maxc["n"],
                "b": round(b_at_maxc["b"], 6),
                "sigma_b": round(b_at_maxc["sigma_b"], 6),
            }
            if b_at_maxc
            else None
        ),
        "second_check": {
            "bootstrap": boot,
            "loglinear_ols_at_true_mc": ols,
        },
    }


def analyze_turkey_geojson(rng: random.Random) -> dict:
    raw = json.loads(TURKEY_GEOJSON.read_text(encoding="utf-8"))
    feats = raw["features"]
    by_type: dict[str, list[float]] = {}
    all_mags: list[float] = []
    for f in feats:
        props = f["properties"]
        m = props.get("mag")
        mt = props.get("magType") or "unknown"
        if m is not None:
            mf = float(m)
            all_mags.append(mf)
            by_type.setdefault(mt, []).append(mf)

    def summarize_subset(mags: list[float], note: str) -> dict:
        maxc_r = mc_maxc(mags, correction=0.2)
        mbs_r = mc_mbs(mags)
        mc_chosen = mbs_r["mc"] if mbs_r["mc"] is not None else maxc_r["mc"]
        b_mbs = aki_utsu_b(mags, mbs_r["mc"]) if mbs_r["mc"] is not None else None
        b_maxc = aki_utsu_b(mags, maxc_r["mc"]) if maxc_r["mc"] is not None else None
        boot = bootstrap_b_and_mc(mags, mc_chosen, n_boot=300, rng=rng) if mc_chosen is not None else None
        ols = gr_loglinear_ols_b(mags, mc_chosen) if mc_chosen is not None else None
        return {
            "note": note,
            "n_total": len(mags),
            "min_mag": min(mags),
            "max_mag": max(mags),
            "mc_maxc_plus_0_2": maxc_r,
            "mc_mbs": mbs_r,
            "b_at_mbs": (
                {
                    "mc": mbs_r["mc"],
                    "n": b_mbs["n"],
                    "sample_class": sample_class(b_mbs["n"]),
                    "b": round(b_mbs["b"], 6) if b_mbs["b"] is not None else None,
                    "sigma_b": round(b_mbs["sigma_b"], 6) if b_mbs["sigma_b"] is not None else None,
                }
                if b_mbs
                else None
            ),
            "b_at_maxc": (
                {
                    "mc": maxc_r["mc"],
                    "n": b_maxc["n"],
                    "sample_class": sample_class(b_maxc["n"]),
                    "b": round(b_maxc["b"], 6) if b_maxc["b"] is not None else None,
                    "sigma_b": round(b_maxc["sigma_b"], 6) if b_maxc["sigma_b"] is not None else None,
                }
                if b_maxc
                else None
            ),
            "second_check_at_chosen_mc": {
                "mc_used": mc_chosen,
                "bootstrap": boot,
                "loglinear_ols": ols,
            },
        }

    return {
        "status": "reference, not truth",
        "source_file": "tests/fixtures/turkey_2023_02_06_08.geojson",
        "total_features": len(feats),
        "mag_type_counts": {k: len(v) for k, v in sorted(by_type.items())},
        "spec_compliant_mb_only": summarize_subset(
            by_type["mb"],
            "Tek magType (mb); docs/madencilik.md §0 olcek ayrimi kuralina uygun referans.",
        ),
        "all_mag_types_mixed_reference_only": summarize_subset(
            all_mags,
            "Tum magType karisik (mb+mwr+mww); yalnizca karsilastirma referansi, gercek deger degildir.",
        ),
    }


def main() -> None:
    rng = random.Random(SEED)

    # (a) b = 1.0, Mc = 2.5
    case_a = generate_gr_catalogue(rng, "a", b_true=1.0, mc_true=2.5, n_complete=1500, n_incomplete=350)
    write_csv(OUT_DIR / "case_a_b1_0.csv", case_a)
    exp_a = analyze_gr_case(case_a, b_true=1.0, mc_true=2.5, rng=rng)
    write_json(OUT_DIR / "case_a_b1_0_expected.json", exp_a)

    # (b) b = 0.8, Mc = 3.0
    case_b = generate_gr_catalogue(rng, "b", b_true=0.8, mc_true=3.0, n_complete=1500, n_incomplete=350)
    write_csv(OUT_DIR / "case_b_b0_8.csv", case_b)
    exp_b = analyze_gr_case(case_b, b_true=0.8, mc_true=3.0, rng=rng)
    write_json(OUT_DIR / "case_b_b0_8_expected.json", exp_b)

    # (c) Small background + aftershock catalogue with known true parent
    case_c, gt_c = generate_case_c(rng)
    write_csv(OUT_DIR / "case_c_bg_aftershock.csv", case_c)
    mags_c = [e["mag"] for e in case_c]
    b_c = aki_utsu_b(mags_c, 2.5)
    nn_c, _ = zbz_all_pairs(case_c, b=b_c["b"], q=0.5, d_f=1.6)
    valley_c = find_bimodal_valley_log10_eta([r["log10_eta"] for r in nn_c], bin_width=0.5)
    eta0_c = valley_c["eta0"]
    zbz_clustered = {r["event_id"] for r in nn_c if r["eta"] is not None and r["eta"] < eta0_c}
    true_clustered = {eid for eid, info in gt_c.items() if info["is_clustered"]}
    zbz_f1 = compute_f1(true_clustered, zbz_clustered)
    gk_c = gardner_knopoff(case_c, skip_clustered_as_mainshock=True)
    gk_f1 = compute_f1(true_clustered, set(gk_c["clustered_ids"]))
    # Check exact parent recovery among true aftershocks
    exact_parent_hits = sum(
        1
        for r in nn_c
        if gt_c[r["event_id"]]["is_clustered"]
        and r["parent_id"] == gt_c[r["event_id"]]["true_parent_id"]
    )
    exp_c = {
        "seed": SEED,
        "n_total": len(case_c),
        "mc_assumed": 2.5,
        "b_from_sample": {
            "b": round(b_c["b"], 6),
            "sigma_b": round(b_c["sigma_b"], 6),
            "n": b_c["n"],
        },
        "zbz_params": {"q": 0.5, "d_f": 1.6, "time_unit": "julian_year_365_25d", "dist_unit": "km_2d"},
        "zbz_valley_reference": valley_c,
        "zbz_metrics_vs_ground_truth": {
            **zbz_f1,
            "exact_parent_matches_on_true_aftershocks": exact_parent_hits,
            "n_true_aftershocks": len(true_clustered),
            "target_f1_min": 0.85,
        },
        "gk_metrics_vs_ground_truth": gk_f1,
        "tolerances": {
            "b_abs": 1e-6,
            "log10_eta_abs": 1e-6,
            "f1_min_zbz": 0.85,
        },
        "events_ground_truth_and_expected": [
            {
                "event_id": r["event_id"],
                "true_role": gt_c[r["event_id"]]["true_role"],
                "true_parent_id": gt_c[r["event_id"]]["true_parent_id"],
                "zbz_parent_id": r["parent_id"],
                "zbz_log10_eta": round(r["log10_eta"], 6) if r["log10_eta"] is not None else None,
                "zbz_clustered": r["event_id"] in zbz_clustered,
                "gk_parent_id": gk_c["assigned_parent"][r["event_id"]],
                "gk_clustered": gk_c["assigned_parent"][r["event_id"]] is not None,
            }
            for r in nn_c
        ],
    }
    write_json(OUT_DIR / "case_c_bg_aftershock_expected.json", exp_c)

    # (d) Hand-checkable 6-event case with every T, R, eta and GK decision written out
    case_d = generate_case_d()
    write_csv(OUT_DIR / "case_d_hand_check.csv", case_d)
    b_fixed_d = 1.0
    nn_d, pairs_d = zbz_all_pairs(case_d, b=b_fixed_d, q=0.5, d_f=1.6)
    gk_d = gardner_knopoff(case_d, skip_clustered_as_mainshock=True)
    exp_d = {
        "description": "Elle kontrol edilebilir 6 olaylik ZBZ + GK ornegi (sabit b=1.0, q=0.5, d_f=1.6).",
        "params": {
            "b_fixed": b_fixed_d,
            "q": 0.5,
            "d_f": 1.6,
            "days_per_year": 365.25,
            "gk_skip_clustered_as_mainshock": True,
        },
        "tolerances": {
            "T_rel": 1e-7,
            "R_rel": 1e-7,
            "eta_rel": 1e-7,
            "log10_eta_abs": 1e-7,
            "gk_L_km_rel": 1e-6,
            "gk_T_days_rel": 1e-6,
        },
        "zbz_nearest_neighbours": nn_d,
        "zbz_all_earlier_pairs": pairs_d,
        "gardner_knopoff": {
            "windows_by_event": {
                e["id"]: {
                    "mag": e["mag"],
                    "branch": "M >= 6.5" if e["mag"] >= 6.5 else "M < 6.5",
                    "L_km": round(gk_windows(e["mag"])[0], 6),
                    "T_days": round(gk_windows(e["mag"])[1], 6),
                }
                for e in case_d
            },
            "assigned_parent": gk_d["assigned_parent"],
            "mainshock_ids": gk_d["mainshock_ids"],
            "clustered_ids": gk_d["clustered_ids"],
            "pairwise_decisions": gk_d["decisions"],
        },
    }
    write_json(OUT_DIR / "case_d_hand_check_expected.json", exp_d)

    # (e) Too few events -> 'yetersiz veri'
    case_e = generate_case_e(rng)
    write_csv(OUT_DIR / "case_e_insufficient.csv", case_e)
    mags_e = [e["mag"] for e in case_e]
    mc_e = mc_spec_dispatch(mags_e)
    exp_e = {
        "seed": SEED,
        "n_total": len(case_e),
        "expected_result": "yetersiz veri",
        "mc": mc_e,
        "b_value": {
            "status": "yetersiz veri",
            "reason": "Ham N < 30 oldugundan Mc hesaplanmaz; M >= Mc sonrasi N < 50 oldugundan b maskelidir.",
        },
        "zbz": {
            "status": "yetersiz veri",
            "reason": "b hesaplanamadigindan ZBZ uretilmez (docs/madencilik.md §2).",
        },
        "spec_thresholds_reference": {
            "mc_none_below": 30,
            "mc_maxc_range": [30, 49],
            "mc_mbs_min": 50,
            "b_masked_below": 50,
            "b_coarse_range": [50, 99],
            "b_standard_range": [100, 499],
            "b_high_precision_min": 500,
        },
    }
    write_json(OUT_DIR / "case_e_insufficient_expected.json", exp_e)

    # Real USGS fixture reference (not truth)
    turkey_ref = analyze_turkey_geojson(rng)
    write_json(OUT_DIR / "turkey_2023_02_06_08_reference.json", turkey_ref)

    print("Generated all mining fixtures successfully.")
    print(f"Case A: N={exp_a['n_total']}, MAXC+0.2={exp_a['mc']['maxc_plus_0_2']['mc']}, MBS={exp_a['mc']['mbs']['mc']}, b={exp_a['b_value_at_true_mc']['b']} +/- {exp_a['b_value_at_true_mc']['sigma_b']} (OLS={exp_a['second_check']['loglinear_ols_at_true_mc']['b_ols']})")
    print(f"Case B: N={exp_b['n_total']}, MAXC+0.2={exp_b['mc']['maxc_plus_0_2']['mc']}, MBS={exp_b['mc']['mbs']['mc']}, b={exp_b['b_value_at_true_mc']['b']} +/- {exp_b['b_value_at_true_mc']['sigma_b']} (OLS={exp_b['second_check']['loglinear_ols_at_true_mc']['b_ols']})")
    print(f"Case C: N={exp_c['n_total']}, b={exp_c['b_from_sample']['b']}, ZBZ F1={exp_c['zbz_metrics_vs_ground_truth']['f1']} (exact parents={exact_parent_hits}/{len(true_clustered)}), GK F1={exp_c['gk_metrics_vs_ground_truth']['f1']}")
    print(f"Case D: N={len(case_d)}, GK clustered={gk_d['clustered_ids']}")
    print(f"Case E: N={exp_e['n_total']}, result={exp_e['expected_result']}")
    print(f"Turkey ref (mb): N={turkey_ref['spec_compliant_mb_only']['n_total']}, MAXC+0.2={turkey_ref['spec_compliant_mb_only']['mc_maxc_plus_0_2']['mc']}, MBS={turkey_ref['spec_compliant_mb_only']['mc_mbs']['mc']}, b@MBS={turkey_ref['spec_compliant_mb_only']['b_at_mbs']}")
    print(f"Turkey ref (all): N={turkey_ref['all_mag_types_mixed_reference_only']['n_total']}, MAXC+0.2={turkey_ref['all_mag_types_mixed_reference_only']['mc_maxc_plus_0_2']['mc']}, MBS={turkey_ref['all_mag_types_mixed_reference_only']['mc_mbs']['mc']}, b@MBS={turkey_ref['all_mag_types_mixed_reference_only']['b_at_mbs']}")


if __name__ == "__main__":
    main()
