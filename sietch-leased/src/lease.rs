#[derive(Debug)]
struct LeaderName(String);

#[derive(Debug)]
pub enum Role {
    Leader(LeaderName),
    Follower,
}
