; The counters count submissions. Each step represents one serialized update.
(set-logic QF_LIA)
(define-fun valid ((a Int) (p Int) (c Int) (f Int)) Bool
    (and (>= a 0) (>= p 0) (>= c 0) (>= f 0) (= a (+ p c f))))

(push)
(assert (not (valid 0 0 0 0)))
(check-sat) ; unsat
(pop)

; The events are enqueue (0), retry (1), success (2), and failure (3).
(declare-const event Int)
(declare-const accepted Int)
(declare-const pending Int)
(declare-const completed Int)
(declare-const failed Int)
(define-fun enqueue () Bool (= event 0))
(define-fun success () Bool (= event 2))
(define-fun failure () Bool (= event 3))
(define-fun next-accepted () Int (+ accepted (ite enqueue 1 0)))
(define-fun next-pending () Int (+ pending (ite enqueue 1 (ite (or success failure) (- 1) 0))))
(define-fun next-completed () Int (+ completed (ite success 1 0)))
(define-fun next-failed () Int (+ failed (ite failure 1 0)))

(push)
(assert (and (<= 0 event) (<= event 3) (or enqueue (> pending 0))))
(assert (valid accepted pending completed failed))
(assert (not (valid next-accepted next-pending next-completed next-failed)))
(check-sat) ; unsat
(pop)

; The old pending-ID set counted two accepted submissions with the same ID once.
(declare-const first-id Int)
(declare-const second-id Int)
(define-fun old-pending () Int (ite (= first-id second-id) 1 2))
(assert (not (valid 2 old-pending 0 0)))
(check-sat) ; sat
(get-value (first-id second-id old-pending))
