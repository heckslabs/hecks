/-
Collection algebra for Hecks 8.0 (work item W2, collection-algebra-lean-module-compiles-without-sorry).

Candidate from PR #2328 (docs/plans/8.0/collection-algebra/CollectionAlgebra.lean), repaired and extended:
* `select_fusion` and `project_fusion` no longer use a reverse rewrite of a definition (which
  `simp` refuses); they rest on `List.filter_filter` and `List.map_map`.
* One reducer shape (identity, lift, combine, finalize) with its laws; a lawful reducer folds a
  concatenation as the combine of the two folds (the partition law that makes a reduction
  splittable and parallel).
* count, sum, min, max, any, all and average as reducers; count and sum also carry an inverse.
* Empty collections reduce to the identity.
* 64-bit overflow: a sum that checks the 64-bit range after EVERY step is not associative
  (counterexample below), so it cannot be split; checking the range once, at finalize, keeps the
  partition law and faults exactly when the true total leaves the range.
* Float refusal: a sum over values refuses a list holding any Float.
* The pipeline where, then order, then limit, then reduce: limit bounds the count, and when the
  limit does not cut, order does not change the result of a commutative reducer.
No `sorry`, no `admit`, no axiom of our own.
-/

namespace Hecks.CollectionAlgebra

variable {α β γ σ ρ : Type}

/-! ## Select and project -/

def select (p : α → Bool) (xs : List α) : List α := xs.filter p

def project (f : α → β) (xs : List α) : List β := xs.map f

theorem select_fusion (p q : α → Bool) (xs : List α) :
    select q (select p xs) = select (fun x => p x && q x) xs := by
  unfold select
  rw [List.filter_filter]
  congr 1
  funext x
  exact Bool.and_comm (q x) (p x)

theorem project_fusion (f : α → β) (g : β → γ) (xs : List α) :
    project g (project f xs) = project (fun x => g (f x)) xs := by
  unfold project
  rw [List.map_map]
  rfl

/-! ## One reducer shape -/

/-- A reduction: an identity for the empty collection, how one element becomes a partial
result, how two partial results combine, and how the final partial result is read out. -/
structure Reducer (α σ ρ : Type) where
  identity : σ
  lift : α → σ
  combine : σ → σ → σ
  finalize : σ → ρ

namespace Reducer

def run (r : Reducer α σ ρ) : List α → σ
  | [] => r.identity
  | x :: xs => r.combine (r.lift x) (r.run xs)

def result (r : Reducer α σ ρ) (xs : List α) : ρ := r.finalize (r.run xs)

/-- The laws that make a reduction splittable. -/
structure Lawful (r : Reducer α σ ρ) : Prop where
  assoc : ∀ a b c, r.combine (r.combine a b) c = r.combine a (r.combine b c)
  left_id : ∀ a, r.combine r.identity a = a
  right_id : ∀ a, r.combine a r.identity = a

/-- Empty collections reduce to the identity. -/
theorem run_nil (r : Reducer α σ ρ) : r.run [] = r.identity := rfl

theorem result_nil (r : Reducer α σ ρ) : r.result [] = r.finalize r.identity := rfl

/-- The partition law: folding a concatenation is combining the two folds. -/
theorem run_append (r : Reducer α σ ρ) (h : r.Lawful) (xs ys : List α) :
    r.run (xs ++ ys) = r.combine (r.run xs) (r.run ys) := by
  induction xs with
  | nil => simp [run, h.left_id]
  | cons x xs ih =>
    simp only [List.cons_append, run]
    rw [ih, h.assoc]

/-- A commutative lawful reducer does not depend on the order of the collection. -/
theorem run_perm (r : Reducer α σ ρ) (h : r.Lawful)
    (comm : ∀ a b, r.combine a b = r.combine b a) {l₁ l₂ : List α} (p : l₁.Perm l₂) :
    r.run l₁ = r.run l₂ := by
  induction p with
  | nil => rfl
  | cons x _ ih => simp only [run]; rw [ih]
  | swap x y l =>
    simp only [run]
    rw [← h.assoc, ← h.assoc, comm (r.lift y) (r.lift x)]
  | trans _ _ ih₁ ih₂ => exact ih₁.trans ih₂

end Reducer

/-! ## The reducers -/

def count : Reducer α Nat Nat := ⟨0, fun _ => 1, (· + ·), id⟩

def sum : Reducer Int Int Int := ⟨0, id, (· + ·), id⟩

def anyOf (p : α → Bool) : Reducer α Bool Bool := ⟨false, p, (· || ·), id⟩

def allOf (p : α → Bool) : Reducer α Bool Bool := ⟨true, p, (· && ·), id⟩

def optMin : Option Int → Option Int → Option Int
  | none, b => b
  | a, none => a
  | some a, some b => some (min a b)

def optMax : Option Int → Option Int → Option Int
  | none, b => b
  | a, none => a
  | some a, some b => some (max a b)

def minimum : Reducer Int (Option Int) (Option Int) := ⟨none, some, optMin, id⟩

def maximum : Reducer Int (Option Int) (Option Int) := ⟨none, some, optMax, id⟩

theorem count_lawful : (count : Reducer α Nat Nat).Lawful :=
  ⟨fun a b c => Nat.add_assoc a b c, fun a => Nat.zero_add a, fun a => Nat.add_zero a⟩

theorem sum_lawful : sum.Lawful :=
  ⟨fun a b c => Int.add_assoc a b c, fun a => Int.zero_add a, fun a => Int.add_zero a⟩

theorem anyOf_lawful (p : α → Bool) : (anyOf p).Lawful :=
  ⟨fun a b c => Bool.or_assoc a b c, fun a => Bool.false_or a, fun a => Bool.or_false a⟩

theorem allOf_lawful (p : α → Bool) : (allOf p).Lawful :=
  ⟨fun a b c => Bool.and_assoc a b c, fun a => Bool.true_and a, fun a => Bool.and_true a⟩

theorem minimum_lawful : minimum.Lawful := by
  refine ⟨?_, ?_, ?_⟩
  · intro a b c
    cases a <;> cases b <;> cases c <;> simp [minimum, optMin] <;> omega
  · intro a; cases a <;> rfl
  · intro a; cases a <;> rfl

theorem maximum_lawful : maximum.Lawful := by
  refine ⟨?_, ?_, ?_⟩
  · intro a b c
    cases a <;> cases b <;> cases c <;> simp [maximum, optMax] <;> omega
  · intro a; cases a <;> rfl
  · intro a; cases a <;> rfl

/-- What each reducer computes. -/
theorem count_run (xs : List α) : count.run xs = xs.length := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [Reducer.run]; rw [ih]; simp [count]; omega

theorem sum_run (xs : List Int) : sum.run xs = xs.sum := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [Reducer.run]; rw [ih]; simp [sum]

theorem anyOf_run (p : α → Bool) (xs : List α) : (anyOf p).run xs = xs.any p := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [Reducer.run]; rw [ih]; simp [anyOf]

theorem allOf_run (p : α → Bool) (xs : List α) : (allOf p).run xs = xs.all p := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [Reducer.run]; rw [ih]; simp [allOf]

/-- Quantifier duality: all is not-any-not. -/
theorem all_eq_not_any_not (p : α → Bool) (xs : List α) :
    (allOf p).run xs = !((anyOf (fun x => !p x)).run xs) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp only [Reducer.run, allOf, anyOf] at *
    rw [ih]
    cases p x <;> simp

/-- min and max of an empty collection are absent, never a made-up number. -/
theorem minimum_nil : minimum.result [] = none := rfl
theorem maximum_nil : maximum.result [] = none := rfl

/-- count and sum have an inverse: a partial result can be taken back out. -/
theorem count_inverse (a b : Nat) : (count : Reducer α Nat Nat).combine a b - b = a := by
  simp [count]

theorem sum_inverse (a b : Int) : sum.combine a b - b = a := by
  simp [sum]

/-! ## Average -/

structure AverageState where
  total : Int
  count : Nat
  deriving DecidableEq, Repr

def average : Reducer Int AverageState (Option (Int × Nat)) :=
  ⟨⟨0, 0⟩, fun x => ⟨x, 1⟩, fun a b => ⟨a.total + b.total, a.count + b.count⟩,
   fun s => if s.count = 0 then none else some (s.total, s.count)⟩

theorem average_lawful : average.Lawful := by
  refine ⟨?_, ?_, ?_⟩
  · intro a b c; cases a; cases b; cases c
    simp [average, Int.add_assoc, Nat.add_assoc]
  · intro a; cases a; simp [average]
  · intro a; cases a; simp [average]

/-- The average of an empty collection is absent (no division by zero). -/
theorem average_nil : average.result [] = none := rfl

/-- The candidate's partition law, now an instance of the general one. -/
theorem average_partition (xs ys : List Int) :
    average.run (xs ++ ys) = average.combine (average.run xs) (average.run ys) :=
  average.run_append average_lawful xs ys

/-! ## 64-bit overflow -/

def i64Max : Int := 9223372036854775807
def i64Min : Int := -9223372036854775808

def inRange (n : Int) : Bool := decide (i64Min ≤ n) && decide (n ≤ i64Max)

/-- A sum that checks the 64-bit range after every step (`none` is the fault). -/
def stepwiseCombine : Option Int → Option Int → Option Int
  | some a, some b => if inRange (a + b) then some (a + b) else none
  | _, _ => none

/-- Counterexample: checking after every step is not associative, so such a sum cannot be split
or run in parallel. (max + 1) + (-1) faults; max + (1 + (-1)) does not. -/
theorem stepwise_not_assoc :
    stepwiseCombine (stepwiseCombine (some i64Max) (some 1)) (some (-1)) ≠
      stepwiseCombine (some i64Max) (stepwiseCombine (some 1) (some (-1))) := by
  decide

/-- The repair: sum exactly, check the range once at finalize. -/
def checkedSum : Reducer Int Int (Option Int) :=
  ⟨0, id, (· + ·), fun n => if inRange n then some n else none⟩

theorem checkedSum_lawful : checkedSum.Lawful :=
  ⟨fun a b c => Int.add_assoc a b c, fun a => Int.zero_add a, fun a => Int.add_zero a⟩

/-- It faults exactly when the true total leaves the 64-bit range. -/
theorem checkedSum_faults_iff (xs : List Int) :
    checkedSum.result xs = none ↔ inRange xs.sum = false := by
  have hrun : checkedSum.run xs = xs.sum := by
    induction xs with
    | nil => rfl
    | cons x xs ih => simp only [Reducer.run]; rw [ih]; simp [checkedSum]
  unfold Reducer.result
  rw [hrun]
  simp only [checkedSum]
  cases inRange xs.sum <;> simp

/-! ## Float refusal -/

inductive Value where
  | int (i : Int)
  | float (f : Float)

def ints : List Value → Option (List Int)
  | [] => some []
  | .int i :: rest => (ints rest).map (i :: ·)
  | .float _ :: _ => none

def sumValues (xs : List Value) : Option Int := (ints xs).map List.sum

/-- A sum over values refuses any list that holds a Float. -/
theorem float_refused (xs : List Value) (f : Float) (h : Value.float f ∈ xs) :
    sumValues xs = none := by
  unfold sumValues
  suffices hs : ints xs = none by rw [hs]; rfl
  induction xs with
  | nil => cases h
  | cons v rest ih =>
    cases v with
    | float g => rfl
    | int i =>
      cases h with
      | tail _ hm => simp [ints, ih hm]

/-- Over integers alone it is the ordinary sum. -/
theorem sumValues_ints (xs : List Int) : sumValues (xs.map Value.int) = some xs.sum := by
  have : ints (xs.map Value.int) = some xs := by
    induction xs with
    | nil => rfl
    | cons x xs ih => simp [ints, ih]
  simp [sumValues, this]

/-! ## The pipeline: where, then order, then limit, then reduce -/

def pipeline (p : α → Bool) (key : α → Int) (n : Nat) (r : Reducer α σ ρ) (xs : List α) : ρ :=
  r.result (((xs.filter p).mergeSort (fun a b => decide (key a ≤ key b))).take n)

/-- The limit bounds the count. -/
theorem pipeline_count (p : α → Bool) (key : α → Int) (n : Nat) (xs : List α) :
    pipeline p key n count xs = min n (xs.filter p).length := by
  unfold pipeline Reducer.result
  rw [count_run]
  simp [count, List.length_take, List.length_mergeSort]

/-- When the limit does not cut, order does not change a commutative reducer's result:
the pipeline equals reducing the selected records. -/
theorem pipeline_uncut (p : α → Bool) (key : α → Int) (n : Nat) (r : Reducer α σ ρ)
    (h : r.Lawful) (comm : ∀ a b, r.combine a b = r.combine b a) (xs : List α)
    (hn : (xs.filter p).length ≤ n) :
    pipeline p key n r xs = r.result (xs.filter p) := by
  unfold pipeline Reducer.result
  have hlen : ((xs.filter p).mergeSort (fun a b => decide (key a ≤ key b))).length ≤ n := by
    rw [List.length_mergeSort]; exact hn
  rw [List.take_of_length_le hlen]
  congr 1
  exact r.run_perm h comm (List.mergeSort_perm _ _)

#print axioms select_fusion
#print axioms project_fusion
#print axioms Reducer.run_append
#print axioms Reducer.run_perm
#print axioms count_lawful
#print axioms sum_lawful
#print axioms anyOf_lawful
#print axioms allOf_lawful
#print axioms minimum_lawful
#print axioms maximum_lawful
#print axioms count_run
#print axioms sum_run
#print axioms anyOf_run
#print axioms allOf_run
#print axioms all_eq_not_any_not
#print axioms count_inverse
#print axioms sum_inverse
#print axioms average_lawful
#print axioms average_partition
#print axioms stepwise_not_assoc
#print axioms checkedSum_lawful
#print axioms checkedSum_faults_iff
#print axioms float_refused
#print axioms sumValues_ints
#print axioms pipeline_count
#print axioms pipeline_uncut

end Hecks.CollectionAlgebra
