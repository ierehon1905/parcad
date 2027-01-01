#pragma once

// PARCAD: what the process does when the kernel cannot get memory. See
// PARCAD-CHANGES.md.

#include <cstdio>
#include <cstdlib>
#include <new>

inline void parcad_memory_ran_out()
{
  std::fputs("\nmemory allocation of the kernel's failed\n", stderr);
  std::abort();
}

inline void parcad_end_when_memory_runs_out()
{
  std::set_new_handler(&parcad_memory_ran_out);
}
