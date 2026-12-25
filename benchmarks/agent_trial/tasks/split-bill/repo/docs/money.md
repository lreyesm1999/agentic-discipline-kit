# Amounts

- An amount is a whole number of cents. Floats are never accepted or returned.
- The parts of an amount always add up to it. When it cannot be divided evenly, the first
  parts get one cent more.
- A refund is a negative amount and follows the same rules: its parts mirror those of the
  positive amount.
- A wrong argument raises `AmountError`, never another exception.
