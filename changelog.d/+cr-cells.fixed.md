- **A `CR` and two spaces count the cells of the line, not its code points.** Two spaces after a `CR` are
  spared unless they blank the whole line (#1193), and the line was measured in code points. A combining mark
  or a conjoining Hangul vowel or final took a cell of its own, so `U+00DA` `0` with two spaces reported
  `deletion` and its NFD spelling, `U` `U+0301` `0`, did not; `U+D55C` and its three jamo split the same way.
  Canonically equivalent text now gets one verdict, as the `anomalies` fuzz target checks.
