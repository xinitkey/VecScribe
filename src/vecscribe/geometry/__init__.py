"""Pure geometry between layout and g-code: no I/O, no machine state."""

from .orientation import Envelope, Orientation, OutOfBoundsError, travel_envelope
from .strokes import Stroke, order_strokes, prepare_strokes, simplify

__all__ = ["Envelope", "Orientation", "OutOfBoundsError", "Stroke", "order_strokes",
           "prepare_strokes", "simplify", "travel_envelope"]
