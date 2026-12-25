//! splice OUT IN...: films made alike, one behind the other.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    println!("{:?}", senses::splice::splice(&a[1..], &a[0]));
}
