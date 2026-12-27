"""Owned settings search; Invoke acceptance precedes the editable provider."""


def find_diagnostics(call, wait, metric, *, find_label="search", query_label="query"):
    call(find_label, "invoke", id="controls.find")
    # Invoke is queued. Entering search retires the button provider and
    # publishes an Edit with ValuePattern under the same AutomationId.
    # Wait on the owned product state before acquiring that new provider;
    # never retry a failed mutation or count an unexecuted action as success.
    wait(lambda: metric(133) == 1, "ordinary search focused")
    call(query_label, "set-value", id="controls.find", text="диагностика отчёт")
    wait(lambda: metric(133) == 1 and metric(135) == 1 and metric(137) == 8,
         "unique diagnostics search result")
