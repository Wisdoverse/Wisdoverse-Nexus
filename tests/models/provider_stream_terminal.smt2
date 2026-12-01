; A decoded event is a delta (0), ignored metadata (1), success (2), or error (3).
; The counters track terminal items already delivered by the adapter.
(set-logic QF_LIA)
(declare-const event Int)
(declare-const live Bool)
(declare-const done Int)
(declare-const errors Int)
(assert (and (<= 0 event) (<= event 3)))
(define-fun valid ((open Bool) (d Int) (e Int)) Bool
    (and (>= d 0) (>= e 0) (= (+ d e) (ite open 0 1))))
(define-fun emit-delta () Bool (and live (= event 0)))
(define-fun next-done () Int (+ done (ite (and live (= event 2)) 1 0)))
(define-fun next-errors () Int (+ errors (ite (and live (= event 3)) 1 0)))
(define-fun next-live () Bool (and live (< event 2)))
(assert (valid live done errors))

; Search for an invalid initial state, a broken step, or a later observable item.
(push)
(assert (or (not (valid true 0 0)) (not (valid next-live next-done next-errors))
            (and (not live) (or next-live emit-delta (distinct next-done done)
                                (distinct next-errors errors)))))
(check-sat) ; unsat
(pop)

; The old fallback appended Done after sending an error.
(push)
(assert (and live (= event 3) (not (valid false (+ next-done 1) next-errors))))
(check-sat) ; sat
(get-value (next-done next-errors))
(pop)
