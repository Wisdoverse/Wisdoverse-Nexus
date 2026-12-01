; Process n returned vectors. Each accepted index occupies one previously empty slot.
; A slot contains -1 if empty, or the ordinal of its response row.
(set-logic QF_AUFLIA)
(declare-const n Int)
(declare-const rows Int)
(declare-const free Int)
(declare-const index Int)
(declare-const other Int)
(declare-const slots (Array Int Int))
(assert (and (> n 0) (<= 0 rows) (< rows n) (= free (- n rows))))
(assert (and (<= 0 index) (< index n) (= (select slots index) (- 1))))
(define-fun empty () (Array Int Int) ((as const (Array Int Int)) (- 1)))
(define-fun placed () (Array Int Int) (store slots index rows))

; Test the induction step. An accepted row fills its own slot, preserves every
; other slot, and consumes one free slot. At row n there are zero free slots.
(push)
(assert (or (distinct (select empty other) (- 1)) (distinct (select placed index) rows)
            (and (distinct index other) (distinct (select placed other) (select slots other)))
            (distinct (- free 1) (- n (+ rows 1)))
            (and (= (+ rows 1) n) (distinct (- free 1) 0))))
(check-sat) ; unsat
(pop)

; Sorting two legal response indices and checking only row count can miss slot 1.
(push)
(declare-const first Int)
(declare-const second Int)
(assert (and (= n 2) (<= 0 first) (<= first second) (< second n)
             (distinct first 1) (distinct second 1)))
(check-sat) ; sat
(get-value (first second))
(pop)
