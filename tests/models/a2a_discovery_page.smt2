; The registry contains n matches. An absent limit is the largest usize.
(set-logic QF_LIA)
(declare-const word-max Int)
(declare-const n Int)
(declare-const offset Int)
(declare-const limit Int)
(declare-const rank Int)
(assert (and (> word-max 0) (<= 0 n word-max) (<= 0 offset word-max)
             (<= 0 limit word-max) (<= 0 rank n)))

(define-fun minimum ((a Int) (b Int)) Int (ite (< a b) a b))
(define-fun start () Int (minimum n offset))
(define-fun end () Int (minimum n (minimum word-max (+ start limit))))
; Rows already copied before visiting the match at rank r.
(define-fun copied ((r Int)) Int (minimum limit (ite (> r offset) (- r offset) 0)))
(define-fun append-row ((r Int)) Bool (and (>= r offset) (< (copied r) limit)))

; Search for a failure of initialization, the induction step, or slice equivalence.
(assert (or (distinct (copied 0) 0)
            (distinct (copied n) (- end start))
            (and (< rank n)
                 (or (distinct (append-row rank) (and (<= start rank) (< rank end)))
                     (distinct (copied (+ rank 1))
                               (+ (copied rank) (ite (append-row rank) 1 0)))))))
(check-sat)
