; Model membership at the count update under the shard write lock.
(set-logic QF_LIA)
(declare-const capacity Int)
(assert (>= capacity 0))
(define-fun valid ((free Int) (reserved Int) (rows Int) (active Int) (retiring Int)) Bool
  (and (>= free 0) (>= reserved 0) (>= active 0) (>= retiring 0)
       (= rows active) (= capacity (+ free reserved active retiring))))
(push)
(assert (not (valid capacity 0 0 0 0)))
(check-sat) ; unsat
(pop)

(declare-const f Int)
(declare-const r Int)
(declare-const n Int)
(declare-const a Int)
(declare-const t Int)
(assert (valid f r n a t))

; Reserve, cancel, publish, remove or expire, and release.
(push)
(assert (not (and
  (=> (> f 0) (valid (- f 1) (+ r 1) n a t))
  (=> (> r 0) (valid (+ f 1) (- r 1) n a t))
  (=> (> r 0) (valid f (- r 1) (+ n 1) (+ a 1) t))
  (=> (> n 0) (valid f r (- n 1) (- a 1) (+ t 1)))
  (=> (> t 0) (valid (+ f 1) r n a (- t 1))))))
(check-sat) ; unsat
(pop)

; Cancel the old add after inserting a row but before storing its permit.
; Dropping the future returns its reservation without removing the row.
(assert (= capacity 1))
(assert (> r 0))
(assert (not (valid (+ f 1) (- r 1) (+ n 1) a t)))
(check-sat) ; sat
(get-value ((+ f 1) (+ n 1) a))
