# Trailhead performance on Apple M1 Pro

Reonix Lab, 23 Dec 2026. Each cell is median wall time for one process running a batch on the default valley. Each version had two warmups and 13 measured runs per mode. Negative changes indicate less time. Runs used separate batches, so system load and clock speed can affect the comparison. No graphics, asset loading or UI was measured.

| Mode | Before ms | Final ms | Change | 95% interval for change | Lab verdict | Baseline ID | Final ID |
|---|---:|---:|---:|---|---|---|---|
| NavMesh | 29.384 | 29.089 | -1.00% | -8.5% to 7.7% | inconclusive | run-1797997022-Ja3vLl | run-1797997081-XJVxyt |
| Octree | 38.654 | 28.415 | -26.49% | -31.1% to -23.6% | improved | run-1797997023-h6qgsP | run-1797997082-mRx06W |
| A* simulation | 52.800 | 46.666 | -11.62% | -14.5% to -8.0% | improved | run-1797997024-SDIFvb | run-1797997083-ZuatUe |
| Flow field | 52.891 | 31.874 | -39.74% | -43.3% to -35.1% | improved | run-1797997025-AEzL68 | run-1797997084-61qqBx |
| Boids | 60.947 | 53.214 | -12.69% | -16.1% to -4.8% | within limit | run-1797997026-hhaA19 | run-1797997085-ep5bV7 |
| RVO | 126.659 | 73.919 | -41.64% | -45.2% to -40.4% | improved | run-1797997028-ITt32w | run-1797997086-QS3bcU |

The benchmark in `examples/path_bench.rs` plans 8,000 NavMesh or 600 Octree routes across four goals. Each simulation batch uses 1,200 steps per reset, skipping the search animation. A* performs 1,000 resets, Flow Field and Boids 60 each and RVO 5. Reonix verified matching stdout for all six pairs. These checksums cover aggregate route and visit counts or agent cost bits. They cannot prove identical paths on all maps.

## Run again

Build the example with optimizations on the example crate, leaving dependencies in the development profile. Run from the project directory. Mode numbers 4 through 9 correspond to A*, NavMesh, Boids, RVO, Flow Field and Octree.

```sh
cargo rustc --locked --example path_bench -- -O
for mode in 4 5 6 7 8 9; do
  reonix agent run_lab '{"action":"benchmark","recipe":{"directory":"'"$PWD"'","command":["./target/debug/examples/path_bench","'"$mode"'"],"warmups":2,"runs":13}}'
done
```

Use `reonix agent compare_lab_runs '{"baseline":"BASELINE_ID","current":"NEW_ID"}'` with the local IDs for the same mode. Reonix stores history on this machine.

