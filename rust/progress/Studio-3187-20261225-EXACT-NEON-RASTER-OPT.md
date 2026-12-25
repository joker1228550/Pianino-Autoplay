# Exact raster optimization

Skip only demonstrably full-coverage flat rows with bounded integral horizontal edges and ordinary RGB colour. Full alpha edge writes preserve prior 24-bit blend semantics. Fractional/partial/clipped cases retain the original path. Compare exact pixels to preserved prior source across 1280 deterministic shapes and paired 121-layer menu workloads at 880x520, 1320x780, 1760x1040 on both OS. No new allocation or GDI resource in production path. Measure exact component, not whole application or T34 closure.
