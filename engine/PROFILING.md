# Foxhound performance profiling

Leila writes the Foxhound run output to the `game-*.log` file in the
launcher logs directory. Each game log starts with a
`LEILA_PROFILE=foxhound-v0.8.2` marker. Foxhound's pinned v0.8.2 source emits
its detailed `info` telemetry by default; no debug/trace flood or extra
per-frame polling is enabled.

## What to inspect

| Area | Log fields / message families | Meaning |
|---|---|---|
| CPU submission | `preparing submissions`, `copying`, `textures` in the frame-rate line | CPU time preparing command lists, copying title buffers, refreshing/detiling textures |
| GPU waits | `waiting for the GPU`, `the card's clock per frame`, `waited for flights`, `submissions sent ahead` | Time blocked on GPU fences, GPU idle time behind CPU submission, and waits grouped by reason |
| CPU copy-back | `copying back`, `bytes copied`, `the relay per frame` | Time and changed bytes copied from shader-written/card-side memory back to title memory |
| Texture work | `the pass over textures picked by index`, `texture refreshes per frame`, `textures picked by index, the queue` | Time spent checking, staging, detiling, creating views, queueing and uploading textures; deferred/held slots |
| VRAM budget / queue | `card accounting`, `the texture queue's room`, `no room, new textures wait` | DXGI local-memory budget, current use, due slots, texture host copies, and whether uploads are blocked for lack of room. `VICTORY_CARD_ACCOUNTING=1` enables the detailed census every five seconds while full (small CPU overhead).
| RAM/VRAM migration | `textures made in the PC's memory`, `textures in the PC's memory let go to be made again in the card's memory` | Texture resources backed in system RAM when VRAM is full, and resources released for recreation in VRAM when room returns |
| Buffer residency/copies | `our passes over copies in the card's memory`, `card copies`, `new memory waited for` | GPU-side buffer copies, dirty-range comparisons and residency waits |

The build script checks that the pinned Foxhound source still contains the
CPU-submission, copy-back, texture-pass, GPU-wait, and RAM/VRAM-residency
instrumentation before compiling. This prevents a future upstream source
change from silently removing a required metric.

## Automated summary and comparison

`engine/tools/analyze_foxhound_log.py` reads one or more `game-*.log` files
without modifying them and reports:

- mean, minimum and maximum FPS, and mean frametime;
- the engine's own per-second p95/p99 frame-time buckets, frame-count
  weighted, plus the worst bucket and the count over 50/100 ms;
- submission preparation cost (frame line, submitting thread, async worker);
- list-thread count and list-translation milliseconds per frame;
- texture-queue lock wait and time held for due slots;
- engine-reported GPU busy percentage and card-idle-behind-CPU time;
- VRAM/shared-memory use and host-memory pressure minima;
- dropped draws and VRAM/queue warnings.

```powershell
python .\engine\tools\analyze_foxhound_log.py "$env:LOCALAPPDATA\Leila\logs\game-before.log"
python .\engine\tools\analyze_foxhound_log.py "$env:LOCALAPPDATA\Leila\logs\game-before.log" "$env:LOCALAPPDATA\Leila\logs\game-after.log" --skip 60 --last 300
```

With two or more logs the first is the baseline and the rest are printed with
their absolute and percentage delta. `--skip` drops the shader-preload and
initial streaming phase; `--last` keeps only the tail. `--json` emits the
same data for scripts. The p95/p99 values are means of the engine's
one-second percentiles, not exact whole-run percentiles; use the raw log when
an exact percentile is required.

CPU load is not recorded by the engine. The GPU percentage is the engine's
own card-clock count, not a driver or PresentMon sample. For the mission's
CPU/GPU load figures, sample the process externally during the same run
(for example Task Manager or PresentMon) and keep those samples with the log.

## How to collect a useful run

1. Start the game normally through Leila and keep the generated
   `game-*.log` file.
2. Run the same route/scene for at least 3–5 minutes after shader preloading.
3. Record the exact resolution, DLSS mode, frame-generation state and scene.
4. Compare the 5-second frame-rate lines and the memory/texture lines over
   the same interval. Do not add CPU and GPU wait times blindly: some Foxhound
   work can overlap, and the card-clock line helps identify CPU starvation.
5. Keep the whole log so spikes can be matched with queue pressure, migration,
   and fence waits.

## Texture queue and mipmap interpretation

- `VICTORY_LEVELS_ON_DEMAND=0` is set by the launcher. Foxhound v0.8.2
  keeps the full mip-chain path enabled; this does not mean every mip is
  resident at every instant. The title streams texture pages progressively.
- A partially mapped texture can be uploaded with the mip data currently
  available and revisited when more pages arrive. The source retries partial
  textures on subsequent frames; some not-yet-mapped entries are rechecked
  later. A nonzero queue is therefore not automatically a permanently stuck
  texture.
- For a healthy, settled scene, the due/waiting counts should trend down or
  stabilize at a small, explainable set, while uploads and mapped bytes
  continue to advance. Persistent growth, repeated no-room messages, staging
  deferrals, or dropped draws indicate a real blockage.
- The queue census is not proof that every texture in the game's asset files
  has been loaded: it covers indexed texture slots observed by Foxhound.
  Depth/stencil planes also have separate handling in the engine.

The telemetry is observational: it does not itself guarantee 30 FPS, cap
system RAM, or prove that a transfer is the bottleneck until a repeatable
gameplay capture shows it. A 3–5 minute game log is required to verify that
this machine's queue drains and mip pages continue arriving.
