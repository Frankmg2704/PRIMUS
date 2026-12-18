use primus::curiosity::{
    CandidateOrigin, CuriosityBudget, CuriosityCandidate, CuriosityCost, CuriosityOutcome,
    CuriosityPolicy, CuriosityScheduler, EnqueueDecision,
};
use serde::Serialize;
use std::env;
use std::fs;
use std::process::ExitCode;

const CANDIDATES_PER_SEED: usize = 128;
const TOP_K: usize = 16;

#[derive(Clone)]
struct Sample {
    candidate: CuriosityCandidate,
    hidden_utility: f64,
    fifo_order: u64,
    random_rank: u64,
    curiosity_score: f64,
}

#[derive(Serialize)]
struct PolicyMetric {
    policy: String,
    selected: usize,
    mean_hidden_utility: f64,
    total_hidden_utility: f64,
}

#[derive(Serialize)]
struct SeedMetric {
    seed: u64,
    policies: Vec<PolicyMetric>,
    curiosity_beats_best_baseline: bool,
}

#[derive(Serialize)]
struct AggregateMetric {
    policy: String,
    mean_hidden_utility: f64,
}

#[derive(Serialize)]
struct BenchmarkReport {
    experiment: &'static str,
    seeds: usize,
    candidates_per_seed: usize,
    top_k: usize,
    seed_results: Vec<SeedMetric>,
    aggregate: Vec<AggregateMetric>,
    curiosity_wins: usize,
    curiosity_win_rate: f64,
    interpretation: &'static str,
}

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / ((1_u64 << 53) as f64)
    }

    fn bounded_noise(&mut self, value: f64, amplitude: f64) -> f64 {
        (value + (self.unit() - self.unit()) * amplitude).clamp(0.0, 1.0)
    }
}

fn generate_samples(seed: u64, policy: CuriosityPolicy, budget: &CuriosityBudget) -> Vec<Sample> {
    let mut rng = Lcg::new(seed);
    let mut samples = Vec::with_capacity(CANDIDATES_PER_SEED);
    for index in 0..CANDIDATES_PER_SEED {
        let true_uncertainty = rng.unit();
        let true_relevance = rng.unit();
        let true_progress = rng.unit();
        let true_success = rng.unit();
        let true_risk = rng.unit() * 0.6;
        let true_interruption = rng.unit() * 0.5;
        let user_priority = (rng.next() % 6) as u8;
        let compute_units = 1 + rng.next() % 15;
        let wall_time_ms = 500 + rng.next() % 2_501;
        let model_calls = (rng.next() % 2) as u32;
        let evidence_items = (rng.next() % 4) as u32;

        let candidate = CuriosityCandidate {
            id: format!("seed-{seed}-candidate-{index:03}"),
            dedupe_key: format!("seed-{seed}-question-{index:03}"),
            question: format!("Synthetic investigation candidate {index}"),
            origin: CandidateOrigin::BlockingUnknown,
            relevance: rng.bounded_noise(true_relevance, 0.12),
            uncertainty: rng.bounded_noise(true_uncertainty, 0.12),
            expected_learning_progress: rng.bounded_noise(true_progress, 0.12),
            success_probability: rng.bounded_noise(true_success, 0.12),
            risk: rng.bounded_noise(true_risk, 0.08),
            interruption_cost: rng.bounded_noise(true_interruption, 0.08),
            user_priority,
            depth: 1,
            created_at_ms: rng.next() % 1_000_000,
            deadline_ms: 1_100_000,
            estimated_cost: CuriosityCost {
                compute_units,
                wall_time_ms,
                model_calls,
                evidence_items,
            },
        };
        let hidden_utility = (true_uncertainty * true_relevance * true_progress * true_success
            - 0.35 * true_risk
            - 0.15 * true_interruption
            - 0.08 * compute_units as f64 / 15.0
            - 0.05 * wall_time_ms as f64 / 3_000.0)
            .clamp(0.0, 1.0);
        let curiosity_score = policy.score(&candidate, budget);
        samples.push(Sample {
            fifo_order: candidate.created_at_ms,
            random_rank: rng.next(),
            candidate,
            hidden_utility,
            curiosity_score,
        });
    }
    samples
}

fn benchmark_policy() -> CuriosityPolicy {
    CuriosityPolicy {
        minimum_score: -1.0,
        cooldown_ms: 0,
        max_queue: CANDIDATES_PER_SEED,
        max_jobs_per_session: TOP_K,
        max_depth: 2,
    }
}

fn benchmark_budget() -> CuriosityBudget {
    CuriosityBudget::new(CuriosityCost {
        compute_units: 256,
        wall_time_ms: 60_000,
        model_calls: 24,
        evidence_items: 48,
    })
}

fn selected<'a>(samples: &'a [Sample], policy: &str) -> Vec<&'a Sample> {
    if policy == "curiosity_score" {
        let mut scheduler =
            CuriosityScheduler::new(benchmark_policy(), benchmark_budget()).expect("valid policy");
        for sample in samples {
            let decision = scheduler
                .enqueue(sample.candidate.clone(), 1_000_000)
                .expect("generated candidate is valid");
            assert_eq!(decision, EnqueueDecision::Queued);
        }
        let mut chosen = Vec::with_capacity(TOP_K);
        while chosen.len() < TOP_K {
            let Some(lease) = scheduler.next_job(1_000_000) else {
                break;
            };
            let sample = samples
                .iter()
                .find(|sample| sample.candidate.id == lease.id)
                .expect("scheduler lease maps to its source candidate");
            chosen.push(sample);
            scheduler
                .finish(
                    &lease.id,
                    CuriosityOutcome::NoProgress,
                    lease.estimated_cost,
                    1_000_001,
                )
                .expect("benchmark lease must finish within budget and deadline");
        }
        return chosen;
    }

    let mut ranked: Vec<&Sample> = samples.iter().collect();
    ranked.sort_by(|left, right| {
        let order = match policy {
            "fifo" => left.fifo_order.cmp(&right.fifo_order),
            "deterministic_random" => left.random_rank.cmp(&right.random_rank),
            "uncertainty_only" => right
                .candidate
                .uncertainty
                .total_cmp(&left.candidate.uncertainty),
            "user_priority_first" => right
                .candidate
                .user_priority
                .cmp(&left.candidate.user_priority),
            _ => std::cmp::Ordering::Equal,
        };
        order.then_with(|| left.candidate.id.cmp(&right.candidate.id))
    });
    ranked.truncate(TOP_K);
    ranked
}

fn metric(samples: &[Sample], policy: &str) -> PolicyMetric {
    let chosen = selected(samples, policy);
    let total: f64 = chosen.iter().map(|sample| sample.hidden_utility).sum();
    PolicyMetric {
        policy: policy.into(),
        selected: chosen.len(),
        mean_hidden_utility: total / chosen.len() as f64,
        total_hidden_utility: total,
    }
}

fn run(seed_count: usize) -> BenchmarkReport {
    let policy = benchmark_policy();
    let budget = benchmark_budget();
    let policy_names = [
        "curiosity_score",
        "fifo",
        "deterministic_random",
        "uncertainty_only",
        "user_priority_first",
    ];
    let mut seed_results = Vec::with_capacity(seed_count);
    let mut aggregate_totals = vec![0.0_f64; policy_names.len()];
    let mut curiosity_wins = 0;

    for offset in 0..seed_count {
        let seed = 10_000 + offset as u64;
        let samples = generate_samples(seed, policy, &budget);
        let policies: Vec<PolicyMetric> = policy_names
            .iter()
            .map(|name| metric(&samples, name))
            .collect();
        for (index, result) in policies.iter().enumerate() {
            aggregate_totals[index] += result.mean_hidden_utility;
        }
        let best_baseline = policies[1..]
            .iter()
            .map(|result| result.mean_hidden_utility)
            .fold(f64::NEG_INFINITY, f64::max);
        let won = policies[0].mean_hidden_utility > best_baseline;
        if won {
            curiosity_wins += 1;
        }
        seed_results.push(SeedMetric {
            seed,
            policies,
            curiosity_beats_best_baseline: won,
        });
    }

    let aggregate = policy_names
        .iter()
        .enumerate()
        .map(|(index, name)| AggregateMetric {
            policy: (*name).into(),
            mean_hidden_utility: aggregate_totals[index] / seed_count as f64,
        })
        .collect();
    BenchmarkReport {
        experiment: "PRIMUS-curiosity-ranking-controls-v0.1",
        seeds: seed_count,
        candidates_per_seed: CANDIDATES_PER_SEED,
        top_k: TOP_K,
        seed_results,
        aggregate,
        curiosity_wins,
        curiosity_win_rate: curiosity_wins as f64 / seed_count as f64,
        interpretation: "Synthetic ranking benchmark only; hidden utility is simulator ground truth, not a real-world measure.",
    }
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let mut output = String::from("curiosity-policy-benchmark.json");
    let mut seeds = 100_usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output" => {
                let Some(value) = args.next() else {
                    eprintln!("--output requires a path");
                    return ExitCode::FAILURE;
                };
                output = value;
            }
            "--seeds" => {
                let Some(value) = args.next() else {
                    eprintln!("--seeds requires a positive integer");
                    return ExitCode::FAILURE;
                };
                let Ok(value) = value.parse::<usize>() else {
                    eprintln!("--seeds requires a positive integer");
                    return ExitCode::FAILURE;
                };
                if value == 0 || value > 10_000 {
                    eprintln!("--seeds must be between 1 and 10000");
                    return ExitCode::FAILURE;
                }
                seeds = value;
            }
            _ => {
                eprintln!("Unknown argument: {arg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let report = run(seeds);
    let Ok(json) = serde_json::to_string_pretty(&report) else {
        eprintln!("Could not serialize curiosity benchmark report");
        return ExitCode::FAILURE;
    };
    if let Err(error) = fs::write(&output, format!("{json}\n")) {
        eprintln!("Could not write benchmark report: {error}");
        return ExitCode::FAILURE;
    }
    println!(
        "Curiosity ranking benchmark: {} seeds; win rate {:.1}%; report {}",
        report.seeds,
        report.curiosity_win_rate * 100.0,
        output
    );
    ExitCode::SUCCESS
}
