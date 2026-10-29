"""faces.py -- reconcile a round's pixel face detections (video.py's near-white rises) with the server's card count
and the reveal order. Pure functions; video.py, aggregate.py and check_cadence.py share them (GW-R1).

The pixel signal cannot tell a turned card from a highlight, a missed turn or the result banner's own white, so a
round is frozen into the face rows only when the detections are exactly one per dealt card, strictly increasing and
all before the result. Anything else is kept as unresolved evidence with its reason. Two errors that cancel (one
missed turn plus one false rise before the result) still pass; the count and the order are what can be checked."""


def reconcile(faces, cards_dealt, result):
    """-> {'resolved': True, 'faces': [...]} or {'resolved': False, 'reason': str}. Times in ms from the commit."""
    if faces is None:
        return {'resolved': False, 'reason': 'no pixel face signal for this round'}
    if result is None:
        return {'resolved': False, 'reason': 'no result beat to order the faces against'}
    if len(faces) != cards_dealt:
        return {'resolved': False, 'reason': f'{len(faces)} detections for {cards_dealt} cards dealt'}
    if any(b <= a for a, b in zip(faces, faces[1:])):
        return {'resolved': False, 'reason': 'detections out of reveal order'}
    if faces and faces[-1] >= result:
        return {'resolved': False, 'reason': f'last face {round(faces[-1] - result)} ms after the result'}
    return {'resolved': True, 'faces': list(faces)}


def of_round(rec):
    """reconcile() of a rounds.jsonl record (video.faces, cards_dealt, dom.result)."""
    return reconcile((rec.get('video') or {}).get('faces'), rec.get('cards_dealt'), (rec.get('dom') or {}).get('result'))


def resolved_faces(rec):
    """The round's faces when they reconcile, else None: the only faces a band may freeze."""
    r = of_round(rec)
    return r['faces'] if r['resolved'] else None
