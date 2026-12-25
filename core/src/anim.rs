//! Spring physics for everything that moves.

/// Damping ratio: just under critical, so motion lands with a very slight, natural overshoot.
const SPRING_ZETA: f32 = 0.86;
const SPRING_REST_POS: f32 = 0.001;
const SPRING_REST_VEL: f32 = 0.02; // units per second

/// A value driven by a damped spring. Retargeting keeps the current velocity, so motion can be
/// interrupted or reversed mid-way without a jump. `duration_ms` sets the stiffness: the spring
/// is visually settled after about that long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatedFloat {
    pub current: f32,
    pub target: f32,
    pub velocity: f32,
    omega: f32,
    zeta: f32,
}

impl Default for AnimatedFloat {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl AnimatedFloat {
    pub fn new(v: f32) -> Self {
        Self {
            current: v,
            target: v,
            velocity: 0.0,
            omega: 0.0,
            zeta: SPRING_ZETA,
        }
    }

    pub fn snap_to(&mut self, v: f32) {
        *self = Self::new(v);
    }

    pub fn animate_to(&mut self, target: f32, duration_ms: f32) {
        if duration_ms <= 0.0 {
            self.snap_to(target);
            return;
        }
        self.target = target;
        self.omega = 7000.0 / duration_ms;
        self.zeta = SPRING_ZETA;
    }

    /// Like `animate_to`, but eases to a stop without passing the target: for scrolling and
    /// for anything that would show the turn back.
    pub fn ease_to(&mut self, target: f32, duration_ms: f32) {
        self.animate_to(target, duration_ms);
        self.zeta = 0.999;
    }

    /// Advances the spring by `dt_ms` using the exact solution, so the path is the same at any
    /// frame rate. Returns `true` while still moving.
    pub fn step(&mut self, dt_ms: f32) -> bool {
        if !self.is_active() {
            self.snap_to(self.target);
            return false;
        }
        let dt = dt_ms.max(0.0) * 0.001;
        let decay_rate = self.zeta * self.omega;
        let damped = self.omega * (1.0 - self.zeta * self.zeta).sqrt();
        let a = self.current - self.target;
        let b = (self.velocity + decay_rate * a) / damped;
        let (sin, cos) = (damped * dt).sin_cos();
        let decay = (-decay_rate * dt).exp();
        self.current = self.target + decay * (a * cos + b * sin);
        self.velocity =
            decay * ((b * damped - decay_rate * a) * cos - (a * damped + decay_rate * b) * sin);
        if self.is_active() {
            true
        } else {
            self.snap_to(self.target);
            false
        }
    }

    pub fn is_active(&self) -> bool {
        self.omega > 0.0
            && ((self.current - self.target).abs() > SPRING_REST_POS
                || self.velocity.abs() > SPRING_REST_VEL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_never_passes_its_target_and_slows_to_a_stop() {
        let mut a = AnimatedFloat::new(0.0);
        a.ease_to(300.0, 220.0);
        let (mut before, mut last_step) = (0.0, f32::MAX);
        let mut frames = 0;
        while a.step(4.0) {
            assert!(a.current >= before && a.current <= 300.01);
            last_step = a.current - before;
            before = a.current;
            frames += 1;
            assert!(frames < 400);
        }
        assert!(last_step < 0.05, "stops gently: {last_step}");
    }
}
