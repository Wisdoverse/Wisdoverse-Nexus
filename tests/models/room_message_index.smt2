; One room, arbitrary finite history. Integers represent IDs and positions.
; The payload represents all mutable message fields. Locks and hashing are outside this model.
(set-logic ALL)
(declare-datatypes () ((Message (message (id Int) (payload Int)))))
(define-sort History () (Array Int Message))
(define-sort Index () (Array Int Int))
(define-fun empty-index () Index ((as const Index) (- 1)))

; A scan returns the first matching position, or -1 if every position differs.
(define-fun first-match ((rows History) (n Int) (key Int) (pos Int)) Bool
  (and (or (= pos (- 1))
           (and (<= 0 pos) (< pos n) (= (id (select rows pos)) key)))
       (forall ((i Int))
         (=> (and (<= 0 i) (< i n) (or (= pos (- 1)) (< i pos)))
             (distinct (id (select rows i)) key)))))

(declare-const rows History)
(declare-const n Int)
(declare-const index Index)
(declare-const key Int)
(declare-const added Message)
(declare-const erased Int)
(declare-const replacement Int)

; Empty creation and room recreation both discard all prior rows and index entries.
(push 1)
(assert (not (first-match rows 0 key (select empty-index key))))
(check-sat) ; unsat
(pop 1)

(assert (>= n 0))
(assert (first-match rows n key (select index key)))
(define-fun appended () History (store rows n added))
(define-fun indexed () Index
  (ite (= (select index (id added)) (- 1))
       (store index (id added) n)
       index))

; Check the induction step for new, duplicate, and unrelated IDs.
(push 1)
(assert (not (first-match appended (+ n 1) key (select indexed key))))
(check-sat) ; unsat
(pop 1)

; Erasure replaces the payload at any existing position while preserving its ID.
(push 1)
(assert (and (<= 0 erased) (< erased n)))
(define-fun redacted () History
  (store rows erased (message (id (select rows erased)) replacement)))
(assert (not (first-match redacted n key (select index key))))
(check-sat) ; unsat
(pop 1)

; Two messages with ID 7 have distinct payloads. Overwriting the index selects the second.
(define-fun duplicates () History (store (store rows 0 (message 7 11)) 1 (message 7 22)))
(define-fun overwritten () Index (store (store empty-index 7 0) 7 1))
(define-fun bad-position () Int (select overwritten 7))
(assert (and (first-match duplicates 2 7 0)
             (not (first-match duplicates 2 7 bad-position))))
(check-sat) ; sat
(get-value (bad-position (payload (select duplicates 0)) (payload (select duplicates bad-position))))
