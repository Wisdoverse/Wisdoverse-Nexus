; Acceptance times and the retry window use one monotonic time unit.
(set-logic QF_LIA)
(declare-const first Int)
(declare-const second Int)
(declare-const now Int)
(declare-const ttl Int)
(define-fun expired ((accepted Int)) Bool (>= (- now accepted) ttl))
(assert (and (<= 0 first) (<= first second) (<= second now) (> ttl 0)))

; A later acceptance cannot expire while an earlier one is live.
(push 1)
(assert (and (not (expired first)) (expired second)))
(check-sat)
(pop 1)

; Renewing the first key in place would break the prefix property.
(declare-const renewed Int)
(assert (and (= first 0) (= second 1) (= renewed 2) (= ttl 3600) (= now 3601)))
(assert (and (not (expired renewed)) (expired second)))
(check-sat)
(get-value (first second renewed now ttl))
