; Integer counts represent exact gauge additions. Each admission supplies its
; post-increment count to the peak tracker, possibly after later admissions.
(set-logic QF_LIA)
(define-fun valid ((entries Int) (active Int) (unpublished Int)
                   (high Int) (shown Int) (owed Int)) Bool
  (and (>= entries 0) (= entries (+ active unpublished))
       (>= shown 0) (>= owed 0) (= high (+ shown owed))))
(push)
(assert (not (valid 0 0 0 0 0 0)))
(check-sat) ; unsat
(pop)

(declare-const n Int)
(declare-const a Int)
(declare-const u Int)
(declare-const h Int)
(declare-const p Int)
(declare-const q Int)
(declare-const observed Int)
(declare-const delta Int)
(define-fun next () Int (ite (> observed h) observed h))
(assert (valid n a u h p q))
(assert (>= observed 0))

; Charge or release an entry, publish a signed active change, record a peak,
; or publish any available peak increment. Publication order is unrestricted.
(push)
(assert (not (and
  (valid (+ n 1) a (+ u 1) h p q)
  (=> (> n 0) (valid (- n 1) a (- u 1) h p q))
  (valid n (+ a delta) (- u delta) h p q)
  (valid n a u next p (+ q (- next h)))
  (=> (and (>= delta 0) (<= delta q))
      (and (>= (+ p delta) p) (valid n a u h (+ p delta) (- q delta))))
  (=> (and (= u 0) (= q 0)) (and (= a n) (= p h))))))
(check-sat) ; unsat
(pop)

; Old absolute stores. Two successful peak updates can reach the gauge in
; reverse order. The first writer overwrites the larger second value.
(declare-const later Int)
(assert (= h 0))
(assert (>= later 0))
(define-fun later-store () Int (ite (> later next) later p))
(define-fun delayed-store () Int (ite (> observed h) observed later-store))
(assert (< delayed-store later-store))
(check-sat) ; sat
(get-value (observed later later-store delayed-store))
