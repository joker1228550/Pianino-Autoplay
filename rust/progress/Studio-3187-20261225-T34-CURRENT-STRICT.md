# Current strict resource screen

Use exact product 9471bdad, one native build for 50- and 1000-cycle jobs, independently verified byte-identical assets and executable. Keep the original three-cycle warmup, medians, no handle/USER/GDI growth and private-byte <=10% thresholds. Explicitly disable Bash errexit only for evidence collection; the original strict failure still fails its native job. Independent Linux readback runs even after a strict failure, without executing PE. No T34 acceptance inferred from a digest benchmark; no leak diagnosis inferred from handle indices.
