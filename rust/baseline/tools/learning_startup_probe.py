"""Bounded read-only startup observer; no action retries or deadline changes."""
def initial_document_probe(test, same_owner, events):
    try:
        return test()
    except ValueError as error:
        if str(error) != "owned window message timed out: 0x8152":
            raise
        events.append({"message": str(error), "read_only": True})
        if len(events) != 1 or not same_owner():
            raise
        return False
