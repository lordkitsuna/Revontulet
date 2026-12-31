# 0025. Near the output first

## Context

Some filters measure many frames and then use a few numbers from each: such as how bright the last
second was. Started in the middle of a clip, all those large frames were made before the
first one was measured. With little memory, the cache also let go of the numbers, and each of them
needed its large frame again.

## Decision

This adds to 0005.

- Of the jobs for the same output frame, the one nearest to the output runs first, counted in
  filters along the longest way. A frame is so used up before the next one is made.
- The cache keeps frames of up to 1 KiB apart from the others, and the memory budget does not
  touch them. 512 are kept: on the GPU each is an allocation, and Vulkan only promises 4096.

## Consequences

Memory for such filters depends on the number of threads, not on how many frames they look at.
Frames straight from a source are an exception: they are made once they are wanted.
With one thread and a budget that barely fits, temporal filters can repeat more work than before.
