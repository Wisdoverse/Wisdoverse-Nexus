; #166: both loops consume the same ordered token weights (None is zero).
; Int represents mathematical weights. clip models saturating usize addition.
; This covers the arithmetic, excluding token estimation and summarizer behavior.
(set-logic QF_LIA)
(declare-const usize_max Int)
(declare-const n Int)
(declare-const target Int)
(assert (and (<= 0 n usize_max) (<= 0 target usize_max)))

(define-fun clip ((a Int)) Int (ite (> a usize_max) usize_max a))
(define-fun limit ((n Int)) Int (ite (> n 0) (- n 1) 0))
(define-fun sub_sat ((a Int) (b Int)) Int (ite (> a b) (- a b) 0))
(define-fun scan_next ((i Int) (freed Int)) Bool
  (and (< i (limit n)) (< freed target)))
(define-fun pop_next ((popped Int) (remaining Int)) Bool
  (and (> (- n popped) 1) (> remaining 0)))
(define-fun synced ((i Int) (popped Int) (freed Int) (remaining Int)) Bool
  (and (= i popped) (<= 0 i (limit n)) (<= 0 freed usize_max)
       (= remaining (sub_sat target freed))))

; Base: the scan has freed zero, and the reference still needs the target.
(push 1)
(assert (not (synced 0 0 0 target)))
(check-sat) ; unsat
(pop 1)

(declare-const i Int)
(declare-const popped Int)
(declare-const freed Int)
(declare-const remaining Int)

; The stops agree, including histories of length 0 or 1. Earlier indices still
; advance, so both choose the shortest sufficient prefix if one is removable.
(push 1)
(assert (synced i popped freed remaining))
(assert (not (= (scan_next i freed) (pop_next popped remaining))))
(check-sat) ; unsat
(pop 1)

; An arbitrary next weight at the shared index preserves the invariant.
; Every advance decreases the nonnegative distance to the finite limit.
(push 1)
(declare-const weight Int)
(assert (and (synced i popped freed remaining) (scan_next i freed)))
(assert (<= 0 weight usize_max))
(assert (not (and (synced (+ i 1) (+ popped 1) (clip (+ freed weight)) (sub_sat remaining weight))
                  (< (- (limit n) (+ i 1)) (- (limit n) i)))))
(check-sat) ; unsat
(pop 1)

; The empty sum is zero. Let prefix and suffix be exact sums before removal.
; On saturation the cache must use a fresh fold over the suffix.
(declare-const prefix Int)
(declare-const suffix Int)
(declare-const incoming Int)
(assert (and (>= prefix 0) (>= suffix 0) (<= 0 incoming usize_max)))
(define-fun cached () Int (clip (+ prefix suffix)))
(define-fun retained () Int
  (ite (= cached usize_max) (clip suffix) (- cached (clip prefix))))
(push 1)
(assert (not (and (= retained (clip suffix))
                  (= (clip (+ retained incoming)) (clip (+ suffix incoming))))))
(check-sat) ; unsat
(pop 1)

; Blind subtraction loses the retained token after a saturated summary.
(push 1)
(assert (and (> usize_max 0) (= prefix usize_max) (= suffix 1)
             (not (= (- cached (clip prefix)) (clip suffix)))))
(check-sat) ; sat
(pop 1)

; A retained old message and a new message can each fit yet exceed the window together.
(declare-const old_tokens Int)
(declare-const new_tokens Int)
(declare-const window Int)
(assert (and (= n 1) (= old_tokens 3) (= new_tokens 3) (= window 4)
             (<= old_tokens window) (<= new_tokens window)
             (<= (+ old_tokens new_tokens) usize_max)
             (= target (- (+ old_tokens new_tokens) window))
             (not (scan_next 0 0)) (> (+ old_tokens new_tokens) window)))
(check-sat) ; sat
(get-value (old_tokens new_tokens window target))
