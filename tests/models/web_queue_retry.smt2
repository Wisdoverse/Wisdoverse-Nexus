; Project a single visit onto one entry shared by every queue snapshot.
; p counts outstanding replays. c counts acknowledgements observed by the store.
(set-logic QF_LIA)
(define-fun valid ((p Int) (c Int) (marked Bool) (queued Bool)) Bool
  (and (>= p 0) (>= c 0) (<= (+ p c) 1)
       (= marked (> (+ p c) 0)) (= queued (= c 0))))
(push)
(assert (not (valid 0 0 false true)))
(check-sat)
(pop)

(declare-const p Int)
(declare-const c Int)
(declare-const marked Bool)
(declare-const queued Bool)
(assert (valid p c marked queued))

; A snapshot can outlive removal. Only the mark prevents another dispatch.
; A failed request releases the mark. A confirmed one keeps it.
(push)
(assert (not (and
  (=> (not marked) (valid (+ p 1) c true queued))
  (=> (> p 0) (valid (- p 1) c false queued))
  (=> (> p 0) (valid (- p 1) (+ c 1) true false)))))
(check-sat)
(pop)

; Previously the store cleared the mark after success. An older snapshot
; could then start a second request despite an observed acknowledgement.
(assert (and (= p 1) (= c 0)))
(define-fun after-ack-p () Int (- p 1))
(define-fun after-ack-c () Int (+ c 1))
(define-fun old-mark () Bool false)
(assert (and (not old-mark) (> (+ after-ack-p 1 after-ack-c) 1)))
(check-sat)
(get-value (p c after-ack-p after-ack-c old-mark))
