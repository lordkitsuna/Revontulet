# Later

Work that is agreed on but not started. Remove an entry when it is done.

## After milestone 6: decode with every video engine of a GPU

One video uses one engine, though some cards have two. Measured on a Radeon RX
6800 XT with the main benchmark (decision 0012, whose "limit" is that of one
engine):

| Copies at once | Time per frame, all together |
|---|---|
| 1 | 2.85 ms |
| 2, seemingly on two engines | 1.5 ms |
| 2, seemingly on one engine | 2.4 ms |
| 4 | 1.2 ms |

- RADV offers one decode queue for each device, so this takes two devices, each
  decoding every other group of pictures. The kernel chooses the engines, and
  may choose the same one twice.
- The second group's frames wait until the first is done: about 3 MB each at
  1080p. That has to stay within the memory budget.

## When the machines are available

- Tests on Intel (Mesa's ANV) and on an integrated GPU, and a benchmark target
  for the latter (decision 0012).
