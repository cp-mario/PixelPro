pub fn for_each_line_point(
    from: (isize, isize),
    to: (isize, isize),
    mut visit: impl FnMut(i128, i128),
) {
    let (mut x, mut y) = (from.0 as i128, from.1 as i128);
    let (end_x, end_y) = (to.0 as i128, to.1 as i128);
    let dx = (end_x - x).abs();
    let step_x = if x < end_x { 1 } else { -1 };
    let dy = -(end_y - y).abs();
    let step_y = if y < end_y { 1 } else { -1 };
    let mut error = dx + dy;

    loop {
        visit(x, y);
        if x == end_x && y == end_y {
            break;
        }
        let twice_error = 2 * error;
        if twice_error >= dy {
            error += dy;
            x += step_x;
        }
        if twice_error <= dx {
            error += dx;
            y += step_y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_traversal_includes_each_endpoint() {
        let mut points = Vec::new();
        for_each_line_point((1, 1), (4, 2), |x, y| points.push((x, y)));

        assert_eq!(points, [(1, 1), (2, 1), (3, 2), (4, 2)]);
    }
}
