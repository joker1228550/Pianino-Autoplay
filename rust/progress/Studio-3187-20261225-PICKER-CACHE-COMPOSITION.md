# 2026-12-25 combined picker and library authority candidate

Base e33804c5. The cumulative picker/text-scale branch 024bcdea passed native first-use 3/3 (51674649356), owned UIA 3/3 (51674649314) and retained text-scale reader 10/10 (51674649296). Independent library candidate 0a1fc5e0 passed both paired jobs and exact mutation oracle (51674569695).

128 warm digest pairs, one marked/all marked, 10000 rows:
- Linux 38901156 -> 1611 ns; 80084479 -> 2385 ns.
- Windows 47593900 -> 4500 ns; 104596800 -> 4800 ns.

Combine the independently verified source changes on a verification-only branch. All nonoverlapping cache blobs are exact existing objects. For the two shared UIA files, reconstruct the exact cache transformation on the common base, then apply it to the current picker implementation. No altered digests or authority rules. Require fresh native tests, full M0, resource and acceptance gates; no publication of a release or production update.
